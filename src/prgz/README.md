# prgz

- Similar to `prcp` but instead of copying a file it gzip compresses it. It draws the same one-line progress bar
  that `prcp` draws, and it closes with the sizes, the duration, and the rates, with the thousands separators of
  your locale (`LC_ALL`, then `LC_NUMERIC`, then `LANG`). It asks before it replaces an output file that's
  already there, the same way `prcp` does; `-y`/`--yes` skips the prompt. The run refuses an
  output path that is a link to a file that is not there.
- On Unix, Ctrl-C, a `kill`, or a closed terminal stops the run and removes the part of the file it wrote. If that
  file was already there and the run replaced it, the part-written file stays. The run then exits 1.
- A second signal ends the run at once, for example when a read of a network disk never returns. A second Ctrl-C
  (exit status 130) or `kill` (143) leaves the part file behind. A second hangup (129) removes the part file first,
  because a closed terminal can send two hangups.
- `nohup prgz ... &` keeps its run when the terminal closes.
- To install: `cargo install --git https://github.com/timmattison/tools prgz`
