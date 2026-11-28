# idear

- IDEA Reaper. Cleans up orphaned .idea directories that remain when you delete a project directory before closing 
  JetBrains IDEs (IntelliJ IDEA, PyCharm, WebStorm, PhpStorm, RubyMine, CLion, DataGrip, GoLand, Rider, Android Studio). 
  These IDEs create .idea directories to store project metadata, but they can become orphaned and waste disk space if 
  you remove the project folder while the IDE is still open. This tool finds directories containing only a .idea 
  subdirectory and can safely remove them.
- Usage examples:
  - `idear` - List directories containing only .idea
  - `idear --delete --dry-run` - Show what would be deleted
  - `idear --delete` - Delete directories after confirmation
  - `idear --delete --force` - Delete without confirmation
- To install: `cargo install --git https://github.com/timmattison/tools idear`
