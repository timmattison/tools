# prgz

- Similar to `prcp` but instead of copying a file it gzip compresses it. It draws the same one-line progress bar
  that `prcp` draws, and it closes with the sizes, the duration, and the rates, with the thousands separators of
  your locale (`LC_ALL`, then `LC_NUMERIC`, then `LANG`). It asks before it replaces an output file that's
  already there, the same way `prcp` does; `-y`/`--yes` skips the prompt. On Unix, Ctrl-C stops the run and
  removes the part of the file it wrote, unless that file was already there and the run replaced it, in which
  case the part-written file stays; a second Ctrl-C ends the run at once and leaves the part file behind either
  way.
- To install: `cargo install --git https://github.com/timmattison/tools prgz`
