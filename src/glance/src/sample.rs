//! One sample of the host: the CPU share, the memory pressure, and the load.

use crate::cpu::{CpuShare, Ticks};
use crate::load::Load;
use crate::pressure::Pressure;

/// One reading of the kernel. Raw values, as the reader gets them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reading {
    /// The CPU tick counters.
    pub ticks: Ticks,
    /// The raw pressure level: 1 is normal, 2 is warn, and 4 is critical. On
    /// macOS, it is `kern.memorystatus_vm_pressure_level`. On Linux,
    /// `procfs::pressure_level` gives it, and 0 is a kernel that gives no
    /// pressure value: it has no pressure file, or it refuses the read of that
    /// file.
    pub pressure_level: i32,
    /// The percentage of the memory that is free. On macOS, it is
    /// `kern.memorystatus_level`. On Linux, `procfs::free_percent` gives it.
    pub free_percent: i32,
    /// The 1-minute load average and the number of cores. On macOS, `getloadavg`
    /// and the `sysctl` `hw.logicalcpu` give them. On Linux, `procfs::load` gives
    /// them.
    pub load: Load,
}

/// One column of each chart.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// The CPU share between two readings.
    pub cpu: CpuShare,
    /// The memory pressure of the later reading.
    pub pressure: Pressure,
    /// The load of the later reading. It is `None` for a sample of a second host
    /// whose `glance` is too old to send its load.
    pub load: Option<Load>,
}

impl Sample {
    /// The CPU share between the two readings, and the pressure and the load of
    /// `later`.
    #[must_use]
    pub fn between(earlier: &Reading, later: &Reading) -> Sample {
        Sample {
            cpu: CpuShare::between(earlier.ticks, later.ticks),
            pressure: Pressure::from_raw(later.pressure_level, later.free_percent),
            load: Some(later.load),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pressure::Level;
    use std::num::NonZeroU32;

    const TOLERANCE: f64 = 1e-12;

    fn load(average: f64) -> Load {
        Load::new(average, NonZeroU32::MIN).expect("a load average")
    }

    #[test]
    fn a_sample_takes_the_cpu_between_the_readings_and_the_rest_of_the_later_one() {
        let earlier = Reading {
            ticks: Ticks::default(),
            pressure_level: 1,
            free_percent: 90,
            load: load(1.5),
        };
        let later = Reading {
            ticks: Ticks {
                user: 50,
                system: 25,
                idle: 25,
                nice: 0,
            },
            pressure_level: 4,
            free_percent: 10,
            load: load(3.42),
        };
        let sample = Sample::between(&earlier, &later);
        assert!((sample.cpu.user() - 0.5).abs() < TOLERANCE);
        assert!((sample.cpu.system() - 0.25).abs() < TOLERANCE);
        assert!((sample.cpu.idle() - 0.25).abs() < TOLERANCE);
        assert_eq!(sample.pressure.level(), Level::Critical);
        assert_eq!(sample.pressure.percent_in_use(), 90);
        assert_eq!(sample.load, Some(load(3.42)));
    }
}
