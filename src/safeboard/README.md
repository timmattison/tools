# safeboard

- Monitors clipboard for dangerous Unicode characters that could be used in copy-paste attacks. Detects invisible 
  characters like zero-width spaces, directional overrides, and private use area characters that attackers use to 
  hide malicious code or commands. Options include `--audible` for sound alerts and `--modify` to prepend a warning 
  to dangerous content. Includes a test script to verify functionality.
- In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
  reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
- To install: `cargo install --git https://github.com/timmattison/tools safeboard`
