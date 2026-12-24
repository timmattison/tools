//! The sandbox of one call: a new store with an empty WASI context, its limits,
//! and the thread that runs it.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use termvideo::Canvas;
use wasmtime::component::{HasData, HasSelf, Linker, Resource, ResourceTable};
use wasmtime::{Engine, ResourceLimiter, Store, Trap, UpdateDeadline};
use wasmtime_wasi::p2::bindings::clocks::monotonic_clock;
use wasmtime_wasi::p2::{subscribe, DynPollable, Pollable};
use wasmtime_wasi::{
    Deterministic, HostWallClock, I32Exit, WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView,
};

use crate::abi::{canvas, log};
use crate::error::CallFailure;
use crate::log::{CallLogHandle, LogSource, PluginLog};

/// The time that both clocks of a plugin always give: the time since the Unix
/// epoch for the wall clock, and the time since the start for the monotonic
/// clock.
pub const FIXED_TIME: Duration = Duration::from_secs(1_000_000_000);

/// The seed of the hash maps of a plugin. The value has no meaning.
const FIXED_SEED: u128 = 0x6e6c_655f_706c_7567_696e_5f73_6565_6421;

/// How often the host stops a call again after its deadline.
const EPOCH_TICK: Duration = Duration::from_millis(100);

/// The size of one element of a WASM table in the memory of the host.
const TABLE_ELEMENT_BYTES: usize = size_of::<usize>();

/// The text of the error of wasmtime when a plugin gives more data than
/// `Store::set_hostcall_fuel` permits. The type of that error is private.
const DATA_REFUSED: &str = "fuel allocated for hostcalls has been exhausted";

/// The limits of one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The memory of the instance in bytes, over all of its memories and
    /// tables. It is also the limit of the data that the plugin gives to the
    /// host in one step, for example in its answer.
    pub memory_bytes: usize,
    /// The work of the call. One unit is about one WASM instruction. A call
    /// that passes this limit fails on each machine.
    pub fuel: u64,
    /// The time that the call can take. It is a backstop for a call that
    /// spends its time in the functions of the host, which use no fuel. Make
    /// it many times the time that `fuel` takes on a slow machine.
    pub deadline: Duration,
}

impl Default for Limits {
    /// 1 GiB of memory, 10 billion units of fuel, and 5 minutes. A machine that
    /// runs one WASM instruction in each nanosecond uses the fuel in 10 seconds.
    fn default() -> Self {
        Self {
            memory_bytes: 1 << 30,
            fuel: 10_000_000_000,
            deadline: Duration::from_secs(300),
        }
    }
}

/// The growth of a memory or a table past the limit, or an answer of the host
/// that is larger than the limit.
#[derive(Debug, thiserror::Error)]
#[error("the instance asked for {asked} bytes of memory")]
pub(crate) struct MemoryRefused {
    pub(crate) asked: usize,
}

/// Bounds the sum of all memories and tables of a store. `StoreLimits` of
/// wasmtime bounds each memory alone, thus a component with many memories
/// passes it.
struct MemoryLimit {
    used: usize,
    limit: usize,
}

impl MemoryLimit {
    /// Takes the growth from `current` to `desired` units of `unit_bytes` bytes,
    /// or fails the call. A growth past `maximum` takes nothing: the runtime
    /// refuses it, and the plugin continues.
    fn grow(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
        unit_bytes: usize,
    ) -> wasmtime::Result<bool> {
        if maximum.is_some_and(|maximum| desired > maximum) {
            return Ok(false);
        }
        let growth = desired.saturating_sub(current).saturating_mul(unit_bytes);
        let asked = self.used.saturating_add(growth);
        if asked > self.limit {
            return Err(MemoryRefused { asked }.into());
        }
        self.used = asked;
        Ok(true)
    }
}

impl ResourceLimiter for MemoryLimit {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.grow(current, desired, maximum, 1)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.grow(current, desired, maximum, TABLE_ELEMENT_BYTES)
    }
}

/// The data of the store of one call.
pub(crate) struct CallState {
    wasi: WasiCtx,
    table: ResourceTable,
    log: CallLogHandle,
    memory: MemoryLimit,
}

impl CallState {
    /// A state with an empty WASI context: no directory, no environment, no
    /// arguments, no network, and a closed standard input.
    fn new(log: CallLogHandle, memory_bytes: usize) -> Self {
        // A cycle with each value of a byte. A plugin that draws again until a
        // number fits a range always comes to its end.
        let random = || Deterministic::new((0..=u8::MAX).collect());
        let wasi = WasiCtxBuilder::new()
            .allow_tcp(false)
            .allow_udp(false)
            .allow_ip_name_lookup(false)
            .wall_clock(FixedClock)
            .secure_random(random())
            .insecure_random(random())
            .insecure_random_seed(FIXED_SEED)
            .stdout(log.stream(LogSource::Stdout))
            .stderr(log.stream(LogSource::Stderr))
            .build();
        Self {
            wasi,
            table: ResourceTable::new(),
            log,
            memory: MemoryLimit {
                used: 0,
                limit: memory_bytes,
            },
        }
    }
}

impl CallState {
    /// Puts the frame of a renderer into the state. Only a function that gets the
    /// answer can take the frame back.
    pub(crate) fn put_frame(&mut self, canvas: Canvas) -> wasmtime::Result<Resource<Canvas>> {
        Ok(self.table.push(canvas)?)
    }

    /// The canvas of `frame`, for a function of the interface `canvas`.
    pub(crate) fn frame(&mut self, frame: &Resource<Canvas>) -> wasmtime::Result<&mut Canvas> {
        Ok(self.table.get_mut(frame)?)
    }

    /// Takes the frame of a renderer out of the state.
    pub(crate) fn take_frame(&mut self, frame: Resource<Canvas>) -> wasmtime::Result<Canvas> {
        Ok(self.table.delete(frame)?)
    }

    /// The memory that the instance of this call can have, in bytes.
    pub(crate) fn memory_limit(&self) -> usize {
        self.memory.limit
    }
}

impl WasiView for CallState {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl log::Host for CallState {
    fn write(&mut self, level: log::Level, message: String) {
        let source = match level {
            log::Level::Debug => LogSource::Debug,
            log::Level::Info => LogSource::Info,
            log::Level::Warn => LogSource::Warn,
            log::Level::Error => LogSource::Error,
        };
        self.log.write_line(source, &message);
    }
}

/// The wall clock of a plugin. It always gives [`FIXED_TIME`].
struct FixedClock;

impl HostWallClock for FixedClock {
    fn resolution(&self) -> Duration {
        Duration::from_nanos(1)
    }

    fn now(&self) -> Duration {
        FIXED_TIME
    }
}

/// The monotonic clock of a plugin. It always gives [`FIXED_TIME`], thus each
/// wait on it ends at once. The clock of `wasmtime-wasi` waits on a real timer,
/// and neither the fuel nor the deadline stops a wait inside the host.
struct FixedMonotonicClock<'a>(&'a mut ResourceTable);

impl HasData for FixedMonotonicClock<'static> {
    type Data<'a> = FixedMonotonicClock<'a>;
}

impl FixedMonotonicClock<'_> {
    /// A pollable that is ready at once.
    fn ready(&mut self) -> wasmtime::Result<Resource<DynPollable>> {
        let ready = self.0.push(Ready)?;
        subscribe(self.0, ready)
    }
}

impl monotonic_clock::Host for FixedMonotonicClock<'_> {
    fn now(&mut self) -> wasmtime::Result<u64> {
        Ok(u64::try_from(FIXED_TIME.as_nanos())?)
    }

    fn resolution(&mut self) -> wasmtime::Result<u64> {
        Ok(1)
    }

    fn subscribe_instant(&mut self, _when: u64) -> wasmtime::Result<Resource<DynPollable>> {
        self.ready()
    }

    fn subscribe_duration(&mut self, _wait: u64) -> wasmtime::Result<Resource<DynPollable>> {
        self.ready()
    }
}

/// A wait that is over.
struct Ready;

#[wasmtime_wasi::async_trait]
impl Pollable for Ready {
    async fn ready(&mut self) {}
}

/// Everything that a plugin can import: WASI 0.2, the log, and the canvas. Only
/// a renderer gets a frame, thus the canvas gives nothing to a different plugin.
pub(crate) fn linker(engine: &Engine) -> wasmtime::Result<Linker<CallState>> {
    let mut linker: Linker<CallState> = Linker::new(engine);
    wasmtime_wasi::p2::add_to_linker_sync(&mut linker)?;
    linker.allow_shadowing(true);
    monotonic_clock::add_to_linker::<_, FixedMonotonicClock<'static>>(&mut linker, |state| {
        FixedMonotonicClock(&mut state.table)
    })?;
    linker.allow_shadowing(false);
    log::add_to_linker::<_, HasSelf<CallState>>(&mut linker, |state| state)?;
    canvas::add_to_linker::<_, HasSelf<CallState>>(&mut linker, |state| state)?;
    Ok(linker)
}

/// Runs the calls of one plugin.
#[derive(Clone)]
pub(crate) struct Sandbox {
    engine: Engine,
    limits: Limits,
}

impl Sandbox {
    pub(crate) fn new(engine: &Engine, limits: Limits) -> Self {
        Self {
            engine: engine.clone(),
            limits,
        }
    }

    /// Runs `body` with a new store, and adds what the plugin wrote to `log`,
    /// also when the call fails.
    ///
    /// The call runs on a thread of its own, for two reasons. The functions of
    /// `wasmtime-wasi` panic when they block on a thread that runs a tokio
    /// runtime, and the editor calls a filter on such a thread. And the thread
    /// of the caller is free to stop the call at its deadline.
    pub(crate) fn run<R: Send>(
        &self,
        log: &PluginLog,
        body: impl FnOnce(&mut Store<CallState>) -> wasmtime::Result<R> + Send,
    ) -> Result<R, CallFailure> {
        let call_log = CallLogHandle::default();
        let expired = Arc::new(AtomicBool::new(false));
        let result = thread::scope(|scope| {
            let (running, ended) = mpsc::channel::<()>();
            let call = {
                let (log, expired) = (call_log.clone(), Arc::clone(&expired));
                thread::Builder::new()
                    .name("nle-plugin".to_owned())
                    .spawn_scoped(scope, move || {
                        let _running = running;
                        body(&mut self.store(log, expired)?)
                    })
                    .map_err(CallFailure::Thread)?
            };
            let mut wait = self.limits.deadline;
            while ended.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
                expired.store(true, Ordering::SeqCst);
                // One engine runs the calls of all plugins, thus this step also
                // wakes the other calls. Each one reads its own flag.
                self.engine.increment_epoch();
                wait = EPOCH_TICK;
            }
            match call.join() {
                Ok(result) => result.map_err(|error| self.failure(&error)),
                Err(_) => Err(CallFailure::HostPanic),
            }
        });
        log.append(&call_log);
        result
    }

    /// A store with the limits of this plugin. The call stops at an epoch after
    /// `expired` is true.
    fn store(
        &self,
        log: CallLogHandle,
        expired: Arc<AtomicBool>,
    ) -> wasmtime::Result<Store<CallState>> {
        let state = CallState::new(log, self.limits.memory_bytes);
        let mut store = Store::new(&self.engine, state);
        store.limiter(|state| &mut state.memory);
        store.set_hostcall_fuel(self.limits.memory_bytes);
        store.set_fuel(self.limits.fuel)?;
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(move |_| {
            Ok(if expired.load(Ordering::SeqCst) {
                UpdateDeadline::Interrupt
            } else {
                UpdateDeadline::Continue(1)
            })
        });
        Ok(store)
    }

    /// The cause of an error of the runtime.
    fn failure(&self, error: &wasmtime::Error) -> CallFailure {
        if let Some(refused) = error.downcast_ref::<MemoryRefused>() {
            return CallFailure::Memory {
                asked: refused.asked,
                limit: self.limits.memory_bytes,
            };
        }
        if error.downcast_ref::<I32Exit>().is_some() {
            return CallFailure::Exit;
        }
        match error.downcast_ref::<Trap>() {
            Some(Trap::OutOfFuel) => CallFailure::Fuel {
                limit: self.limits.fuel,
            },
            Some(Trap::Interrupt) => CallFailure::Deadline {
                limit: self.limits.deadline,
            },
            Some(trap) => CallFailure::Trap(trap.to_string()),
            None => match error.root_cause().to_string() {
                cause if cause.contains(DATA_REFUSED) => CallFailure::Data {
                    limit: self.limits.memory_bytes,
                },
                cause => CallFailure::Runtime(cause),
            },
        }
    }
}
