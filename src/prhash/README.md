# prhash

- Hashes files with the requested hashing algorithm (MD5, SHA1, SHA256, SHA512, Blake3) and shows the progress
  in the console with a beautiful progress bar using Unicode block characters. Outputs results in shasum-compatible
  format. Good for hashing very large files. You must specify the algorithm with `-a/--algorithm`. Press space
  to pause/resume, Ctrl+C to cancel.
- To install: `cargo install --git https://github.com/timmattison/tools prhash`

Hash files with progress display: `prhash -a sha256 file1.txt file2.txt`

**Features:**
- Supports MD5, SHA1, SHA256, SHA512, and Blake3 algorithms
- Beautiful progress bar with Unicode block characters
- Outputs in shasum-compatible format
- Required algorithm selection (no default)
- Pause/resume with spacebar
- Ctrl+C to cancel cleanly with proper terminal cleanup
- Processes multiple files sequentially
- 16MB buffer size for efficient hashing
