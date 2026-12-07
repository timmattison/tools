//! The names of users.

use crate::ids::Uid;

/// The size of the first buffer for a lookup, in bytes.
const START_BUFFER_BYTES: usize = 1024;

/// The size at which the lookup stops to grow its buffer, in bytes.
const MAX_BUFFER_BYTES: usize = 1024 * 1024;

/// Gives the login name of the user with this id, or `None` when no user has
/// this id or the name is not valid UTF-8.
#[must_use]
pub fn user_name(uid: Uid) -> Option<String> {
    let mut size = START_BUFFER_BYTES;
    loop {
        let mut buffer = vec![0_u8; size];
        // SAFETY: `libc::passwd` holds integers and pointers, and the zero
        // value of each is valid.
        let mut entry: libc::passwd = unsafe { std::mem::zeroed() };
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: `entry` and `found` are valid for writes. `buffer` is
        // valid for `size` bytes and outlives the reads below.
        let code = unsafe {
            libc::getpwuid_r(
                uid.get(),
                &raw mut entry,
                buffer.as_mut_ptr().cast::<libc::c_char>(),
                buffer.len(),
                &raw mut found,
            )
        };
        if code == libc::ERANGE && size < MAX_BUFFER_BYTES {
            size = size.saturating_mul(2).min(MAX_BUFFER_BYTES);
            continue;
        }
        if code != 0 || found.is_null() || entry.pw_name.is_null() {
            return None;
        }
        // SAFETY: `getpwuid_r` set `pw_name` to a NUL-terminated string in
        // `buffer`, which is still alive.
        let name = unsafe { std::ffi::CStr::from_ptr(entry.pw_name) };
        return name.to_str().ok().map(str::to_owned);
    }
}

/// Gives the login name of the user with this id, or the id as a number when
/// [`user_name`] gives no name.
#[must_use]
pub fn name_or_number(uid: Uid) -> String {
    user_name(uid).unwrap_or_else(|| uid.to_string())
}

#[cfg(test)]
mod tests {
    use super::{name_or_number, user_name};
    use crate::ids::Uid;
    use crate::process;

    #[test]
    fn the_name_of_the_current_user_is_the_name_that_id_gives() {
        let output = childenv::fixture_command("id").arg("-un").output().unwrap();
        assert!(output.status.success());
        let expected = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            user_name(process::current_uid()).as_deref(),
            Some(expected.trim())
        );
    }

    #[test]
    fn user_zero_is_root() {
        assert_eq!(user_name(Uid::new(0)).as_deref(), Some("root"));
    }

    #[test]
    fn a_uid_that_no_user_has_gives_none() {
        assert_eq!(user_name(Uid::new(4_000_000_000)), None);
    }

    #[test]
    fn a_uid_that_no_user_has_prints_as_its_number_and_root_as_its_name() {
        assert_eq!(name_or_number(Uid::new(4_000_000_000)), "4000000000");
        assert_eq!(name_or_number(Uid::new(0)), "root");
    }
}
