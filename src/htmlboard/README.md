# htmlboard

- Waits for HTML to be put on the clipboard and then pretty prints it and puts it back in the clipboard.
- In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
  reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
- To install: `cargo install --git https://github.com/timmattison/tools htmlboard`
