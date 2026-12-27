#[cfg(test)]
mod tests {
    use tempfile::TempDir;
    use zapret_gui::config::UserLists;

    #[test]
    fn test_user_lists_read_write() {
        let temp_dir = TempDir::new().unwrap();
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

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
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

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
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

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
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

        // Try to read nonexistent file
        let result = lists.read_list("nonexistent");
        assert!(result.is_err());
    }

    #[test]
    fn test_user_lists_validation() {
        let temp_dir = TempDir::new().unwrap();
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

        // Valid content should write
        assert!(lists.write_list("valid", "example.com\n").is_ok());

        // Invalid content should fail
        let result = lists.write_list("invalid", "not a valid domain!\n");
        assert!(result.is_err());
    }

    #[test]
    fn test_user_lists_cache() {
        let temp_dir = TempDir::new().unwrap();
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

        // Write a list
        lists.write_list("cached", "example.com\n").unwrap();

        // Read it (should cache)
        let content1 = lists.read_list("cached").unwrap();
        assert_eq!(content1, "example.com\n");

        // Check cache stats
        let (count, ttl) = lists.cache_stats();
        assert_eq!(count, 1);
        assert_eq!(ttl, 5);

        // Clear cache
        lists.clear_cache();
        let (count, _) = lists.cache_stats();
        assert_eq!(count, 0);
    }
}
