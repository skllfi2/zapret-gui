#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;
    use tempfile::TempDir;
    use zapret_gui::config::UserLists;

    #[test]
    fn test_user_lists_read_write() {
        let temp_dir = TempDir::new().unwrap();
        let lists = UserLists::new(temp_dir.path().to_path_buf());

        // Test write
        let content = "example.com\n测试.com\ntest.org";
        lists.write_list("test-list", content).unwrap();

        // Test read
        let read_content = lists.read_list("test-list").unwrap();
        assert_eq!(read_content, content);
    }

    #[test]
    fn test_user_lists_append() {
        let temp_dir = TempDir::new().unwrap();
        let lists = UserLists::new(temp_dir.path().to_path_buf());

        // Test append
        lists.append_to_list("test-append", "first.com").unwrap();
        lists.append_to_list("test-append", "second.com").unwrap();

        let content = lists.read_list("test-append").unwrap();
        assert!(content.contains("first.com"));
        assert!(content.contains("second.com"));
    }

    #[test]
    fn test_user_lists_list_files() {
        let temp_dir = TempDir::new().unwrap();
        let lists = UserLists::new(temp_dir.path().to_path_buf());

        // Create some test files
        lists.write_list("list1", "test1").unwrap();
        lists.write_list("list2", "test2").unwrap();

        let files = lists.list_files().unwrap();
        assert!(files.contains(&"list1.txt".to_string()));
        assert!(files.contains(&"list2.txt".to_string()));
    }

    #[test]
    fn test_user_lists_nonexistent_file() {
        let temp_dir = TempDir::new().unwrap();
        let lists = UserLists::new(temp_dir.path().to_path_buf());

        // Try to read nonexistent file
        let result = lists.read_list("nonexistent");
        assert!(result.is_err());
    }
}
