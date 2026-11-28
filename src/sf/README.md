# sf (size of files)

- Shows you the total size of files in the specified directories (and subdirectories) in a human-readable format. 
  Supports optional filtering by suffix (e.g. `--suffix .mkv`), prefix (e.g. `--prefix IMG_`), or substring 
  (e.g. `--substring G_00`). Without filters, it shows the total size of all files. Doesn't assume suffixes have 
  a period in front of them so you need to include that if you want it.
- To install: `cargo install --git https://github.com/timmattison/tools sf`

Just run `sf --suffix .mkv` and you'll see the size of all of the `.mkv` files in the current directory and all
subdirectories. I use it to figure out how large my videos are in a certain directory before trying to move them around.
