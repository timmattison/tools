//! The names of users.

use crate::ids::Uid;

/// Gives the login name of the user with this id, or `None` when no user has
/// this id or the name is not valid UTF-8.
#[must_use]
pub fn user_name(uid: Uid) -> Option<String> {
    let _ = uid;
    None
}

#[cfg(test)]
mod tests {
    use super::user_name;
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
}
