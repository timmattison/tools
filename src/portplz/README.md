# portplz

- Generates an unprivileged port number based on the name of the current directory, the git branch, and the current
  user. Mixing in the user lets two people run the same branch of the same repo at the same time without colliding.
  Because the user is mixed in, the derived port is *not* the same across machines by default — different
  deployments, instances, or VMs run the service under different uids and so land on different ports. To get a port
  that stays consistent across deployments and separate instances/VMs — say, for a service living behind a reverse
  proxy — set `PORTPLZ_UID` to the same fixed integer on each, which overrides the detected user and pins the port.
    - `-n/--name <NAME>` names one application apart from the others in the same repo, so a project that holds a
      site and an API gives each of them its own port: `portplz --name api` and `portplz --name tim.mattison.org`
      differ from each other and from the plain `portplz`. The name is a third component beside the repo and the
      branch and replaces neither, so the same name in two repos still gives two ports. Every port derived without
      a name keeps the value it has today. An empty name is refused, so `portplz -n "$APP"` with `APP` unset gives
      an error and not a different port.
- To install: `cargo install --git https://github.com/timmattison/tools portplz`
