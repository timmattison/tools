use std::fmt;

/// The host that `gh` talks to when `GH_HOST` is not set.
const GITHUB_HOST: &str = "github.com";

/// The SSH host of GitHub on port 443. It names the same service as `github.com`.
const GITHUB_SSH_HOST: &str = "ssh.github.com";

/// The suffix that many remote URLs add to the name of a repository.
const GIT_SUFFIX: &str = ".git";

/// The URL schemes that name a remote on a network host.
const NETWORK_SCHEMES: [&str; 4] = ["ssh", "https", "http", "git"];

/// Splits the URL of a remote into its host and its path.
///
/// The URL form `scheme://[user@]host[:port]/path` and the scp-like form
/// `[user@]host:path` both work. The host keeps its original case and loses
/// the user and the port. Returns `None` for a scheme that is not a network
/// scheme, for a local path, and for a port that is not a number.
fn split_host_and_path(url: &str) -> Option<(&str, &str)> {
    if let Some((scheme, rest)) = url.split_once("://") {
        if !NETWORK_SCHEMES
            .iter()
            .any(|known| known.eq_ignore_ascii_case(scheme))
        {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        let host_and_port = authority
            .rsplit_once('@')
            .map_or(authority, |(_, after)| after);
        return match host_and_port.split_once(':') {
            Some((host, port)) => (!port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()))
                .then_some((host, path)),
            None => Some((host_and_port, path)),
        };
    }
    let (before, path) = url.split_once(':')?;
    if before.contains('/') {
        return None;
    }
    let host = before.rsplit_once('@').map_or(before, |(_, after)| after);
    Some((host, path))
}

/// Tells if `part` is a valid owner or repository name.
///
/// The part is not empty and holds only ASCII letters, digits, `-`, `_`, and
/// `.`. A part of only `.git` is not a name, because the caller has already
/// removed one `.git` suffix and an empty name is left.
fn is_name_part(part: &str) -> bool {
    !part.is_empty()
        && part
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Splits the path of a remote URL into the owner and the name.
///
/// A trailing `/` and a trailing `.git` are optional. Returns `None` for a path
/// that is not exactly `OWNER/NAME`.
fn split_owner_and_name(path: &str) -> Option<(&str, &str)> {
    let path = path.strip_suffix('/').unwrap_or(path);
    let path = path.strip_suffix(GIT_SUFFIX).unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    (is_name_part(owner) && is_name_part(name)).then_some((owner, name))
}

/// A repository on GitHub, named by host, owner, and name.
///
/// `gh pr list` asks one repository for its pull requests. This type holds the
/// three parts that name that repository. The host is in lowercase, because
/// host names ignore ASCII case.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct GithubRepo {
    host: String,
    owner: String,
    name: String,
}

impl GithubRepo {
    /// Reads the URL of a git remote.
    ///
    /// Returns `Some` only when the host is `github.com`, `ssh.github.com`, or
    /// equals `extra_host`. The host `ssh.github.com` is the SSH host of GitHub
    /// on port 443, so it counts as `github.com` and is stored as such. The
    /// caller passes the value of the `GH_HOST` environment variable as
    /// `extra_host`. An empty `extra_host` matches nothing.
    ///
    /// The function accepts the scp-like form `[user@]HOST:OWNER/NAME` and the
    /// URL forms `ssh://`, `https://`, `http://`, and `git://`. A trailing `/`
    /// and a trailing `.git` are optional. It returns `None` for local paths,
    /// `file://` URLs, other hosts, and paths that are not exactly
    /// `OWNER/NAME`. An SSH alias such as `github-work` is another host, so it
    /// returns `None` too.
    #[must_use]
    pub fn from_remote_url(url: &str, extra_host: Option<&str>) -> Option<Self> {
        let (host, path) = split_host_and_path(url)?;
        let host = host.to_ascii_lowercase();
        let host = if host == GITHUB_SSH_HOST {
            GITHUB_HOST.to_owned()
        } else {
            host
        };
        let wanted = host == GITHUB_HOST
            || extra_host
                .is_some_and(|extra| !extra.is_empty() && host == extra.to_ascii_lowercase());
        if !wanted {
            return None;
        }
        let (owner, name) = split_owner_and_name(path)?;
        Some(Self {
            host,
            owner: owner.to_owned(),
            name: name.to_owned(),
        })
    }
}

impl GithubRepo {
    /// The host, in lowercase. `ssh.github.com` is stored as `github.com`.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The owner of the repository, in the case that the URL gave.
    #[must_use]
    pub fn owner(&self) -> &str {
        &self.owner
    }

    /// The name of the repository, with no `.git` suffix.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

/// Reads the URL of a git remote on any network host, and gives `owner/name`.
///
/// Use it to name a repository in text. To ask GitHub about a repository, use
/// [`GithubRepo::from_remote_url`], which also reads the host.
///
/// Returns `None` for a local path, for a `file://` URL, and for a path that is
/// not exactly `OWNER/NAME`.
#[must_use]
pub fn owner_and_name(url: &str) -> Option<String> {
    let (_host, path) = split_host_and_path(url)?;
    let (owner, name) = split_owner_and_name(path)?;
    Some(format!("{owner}/{name}"))
}

impl fmt::Display for GithubRepo {
    /// Writes `host/owner/name`, the form that `gh pr list --repo` takes.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}/{}", self.host, self.owner, self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads `url` with no extra host and gives the `host/owner/name` form.
    fn parsed(url: &str) -> Option<String> {
        GithubRepo::from_remote_url(url, None).map(|repo| repo.to_string())
    }

    #[test]
    fn the_accessors_give_the_three_parts() {
        let repo = GithubRepo::from_remote_url("git@ssh.github.com:Owner/na-me.git", None).unwrap();
        assert_eq!(repo.host(), "github.com");
        assert_eq!(repo.owner(), "Owner");
        assert_eq!(repo.name(), "na-me");
    }

    #[test]
    fn the_host_accessor_gives_lowercase_for_an_extra_host() {
        let repo =
            GithubRepo::from_remote_url("https://GHE.Example.com/o/n", Some("ghe.example.com"))
                .unwrap();
        assert_eq!(repo.host(), "ghe.example.com");
    }

    #[test]
    fn scp_like_form_is_read_with_and_without_dot_git() {
        assert_eq!(
            parsed("git@github.com:owner/name.git").as_deref(),
            Some("github.com/owner/name")
        );
        assert_eq!(
            parsed("git@github.com:owner/name").as_deref(),
            Some("github.com/owner/name")
        );
        assert_eq!(
            parsed("github.com:owner/name").as_deref(),
            Some("github.com/owner/name")
        );
    }

    #[test]
    fn https_form_is_read_in_every_spelling() {
        for url in [
            "https://github.com/owner/name",
            "https://github.com/owner/name.git",
            "https://github.com/owner/name/",
            "https://github.com/owner/name.git/",
            "https://user@github.com/owner/name",
            "https://github.com:443/owner/name",
            "http://github.com/owner/name",
        ] {
            assert_eq!(
                parsed(url).as_deref(),
                Some("github.com/owner/name"),
                "{url}"
            );
        }
    }

    #[test]
    fn ssh_and_git_schemes_are_read() {
        for url in [
            "ssh://git@github.com/owner/name.git",
            "ssh://git@github.com:22/owner/name.git",
            "git://github.com/owner/name.git",
            "HTTPS://github.com/owner/name",
        ] {
            assert_eq!(
                parsed(url).as_deref(),
                Some("github.com/owner/name"),
                "{url}"
            );
        }
    }

    #[test]
    fn the_ssh_host_of_github_on_port_443_is_github() {
        for url in [
            "ssh://git@ssh.github.com:443/owner/name.git",
            "git@ssh.github.com:owner/name.git",
            "ssh://git@SSH.GitHub.com:443/owner/name",
        ] {
            assert_eq!(
                parsed(url).as_deref(),
                Some("github.com/owner/name"),
                "{url}"
            );
        }
    }

    #[test]
    fn host_comparison_ignores_case_and_stores_lowercase() {
        assert_eq!(
            parsed("git@GitHub.com:owner/name.git").as_deref(),
            Some("github.com/owner/name")
        );
    }

    #[test]
    fn extra_host_is_matched_only_when_given_and_not_empty() {
        let url = "git@ghe.example.com:org/repo.git";
        let repo = GithubRepo::from_remote_url(url, Some("ghe.example.com")).unwrap();
        assert_eq!(repo.to_string(), "ghe.example.com/org/repo");
        assert!(GithubRepo::from_remote_url(url, Some("GHE.Example.com")).is_some());
        assert!(GithubRepo::from_remote_url(url, None).is_none());
        assert!(GithubRepo::from_remote_url(url, Some("")).is_none());
        assert!(GithubRepo::from_remote_url("git@:org/repo.git", Some("")).is_none());
        assert!(GithubRepo::from_remote_url(url, Some("other.example.com")).is_none());
    }

    #[test]
    fn the_owner_and_the_name_are_read_on_each_network_host() {
        for url in [
            "git@github.com:Owner/na-me.git",
            "git@github-work:Owner/na-me.git",
            "https://gitlab.com/Owner/na-me",
            "ssh://git@git.example.com:2222/Owner/na-me.git/",
        ] {
            assert_eq!(owner_and_name(url).as_deref(), Some("Owner/na-me"), "{url}");
        }
    }

    #[test]
    fn a_url_with_no_owner_gives_no_owner_and_name() {
        for url in [
            "/srv/git/name.git",
            "../name",
            "file:///srv/owner/name.git",
            "https://gitlab.com/group/subgroup/name",
            "https://example.com/name",
            "",
        ] {
            assert_eq!(owner_and_name(url), None, "{url}");
        }
    }

    #[test]
    fn urls_that_are_not_a_github_repository_are_refused() {
        for url in [
            "git@gitlab.com:owner/name.git",
            "https://gitlab.com/owner/name",
            "/srv/repo.git",
            "../repo",
            "file:///srv/x.git",
            "git@github-work:owner/name.git",
            "https://github.com/a/b/c",
            "https://github.com/owner",
            "https://github.com/owner/",
            "https://github.com//name",
            "https://github.com/owner/.git",
            "https://github.com/owner/na me",
            "https://github.com/owner/na\u{e9}me",
            "https://github.com/\u{65e5}\u{672c}/name",
            "",
        ] {
            assert_eq!(parsed(url), None, "{url}");
        }
    }
}
