# update-aws-credentials

- Takes AWS credentials from your clipboard in the format provided by AWS SSO and writes it to
  your AWS config file. This is useful if you're using AWS SSO and you want to use the AWS CLI locally.
- In a mosh-rs session, it reads the clipboard of your client computer through the `pbpaste` shim that the
  mosh-rs server puts on `PATH`. That read needs `MOSH_ALLOW_PASTE=1` on the client. When paste is off, the shim
  runs the next `pbpaste` on `PATH`, which is the `pbpaste` of the server.
- To install: `cargo install --git https://github.com/timmattison/tools update-aws-credentials`

Just run `update-aws-credentials` and it will take the AWS credentials from your clipboard and write them to your AWS config file. If something goes wrong it'll let you know.
