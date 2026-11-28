# tubeboard

- Waits for text that looks like a YouTube video URL to be put on the clipboard and then extracts the video ID from
  it.
  I use this for deep linking videos to my Roku TVs through their APIs.
- In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
  reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
- To install: `cargo install --git https://github.com/timmattison/tools tubeboard`
