//! Tests for the atomic write. The tests of the JSON save in `types` cover the
//! permissions, and the tests of the video export cover a failed write.

use super::*;

/// A program picks its format from the end of the name of the temp file.
#[test]
fn the_temp_file_is_in_the_folder_of_the_output_and_ends_with_the_suffix() {
    let folder = tempfile::tempdir().unwrap();
    let output = folder.path().join("日本語.GIF");

    let file = OutputFile::create(&output, ".GIF").unwrap();

    assert_eq!(file.path().parent(), Some(folder.path()));
    assert!(file.path().to_string_lossy().ends_with(".GIF"));
    assert!(!output.exists(), "the output has no file before the end");
}
