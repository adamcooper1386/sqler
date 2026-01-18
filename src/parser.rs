//! SQL statement parsing and splitting utilities
//!
//! This module provides functions to parse SQL content and split it into individual
//! statements while respecting SQL syntax rules for quotes, comments, and dollar quotes.

/// Check if a statement contains only comments and whitespace
pub fn is_comment_only(statement: &str) -> bool {
    let trimmed = statement.trim();

    if trimmed.is_empty() {
        return true;
    }

    // Check if the entire statement is a line comment (single line only)
    if trimmed.starts_with("--") && !trimmed.contains('\n') {
        return true;
    }

    // Check if the entire statement is a block comment
    if trimmed.starts_with("/*")
        && trimmed.ends_with("*/")
        && !trimmed[2..trimmed.len() - 2].contains("*/")
    {
        return true;
    }

    false
}

/// Preprocess SQL content to remove comment-only lines
/// This helps avoid issues with statements that are just comments
pub fn preprocess_sql_content(content: &str) -> String {
    let lines: Vec<&str> = content.lines().collect();
    let mut processed_lines = Vec::new();

    for line in lines {
        if !is_comment_only(line) {
            processed_lines.push(line);
        }
    }

    processed_lines.join("\n")
}

/// Split SQL statements on semicolons, but respect dollar-quoted strings and single quotes
pub fn split_sql_statements(content: &str) -> Vec<String> {
    // First, preprocess to remove comment-only lines
    let preprocessed = preprocess_sql_content(content);

    let mut statements = Vec::new();
    let mut current_start = 0;
    let mut in_dollar_quote = false;
    let mut in_single_quote = false;
    let mut dollar_tag = String::new();

    let chars: Vec<char> = preprocessed.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        // Handle SQL line comments (-- to end of line)
        if !in_dollar_quote
            && !in_single_quote
            && ch == '-'
            && i + 1 < chars.len()
            && chars[i + 1] == '-'
        {
            // Skip to end of line
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            if i < chars.len() {
                i += 1; // Skip the newline too
            }
            continue;
        }

        if !in_dollar_quote && !in_single_quote && ch == '\'' {
            // Start of single quoted string
            in_single_quote = true;
            i += 1;
        } else if in_single_quote && ch == '\'' {
            // Check if this is an escaped quote
            if i + 1 < chars.len() && chars[i + 1] == '\'' {
                // Escaped quote, skip both
                i += 2;
                continue;
            }
            // End of single quoted string
            in_single_quote = false;
            i += 1;
        } else if !in_dollar_quote && !in_single_quote && ch == '$' {
            // Check if this starts a dollar quote
            let mut tag = String::from("$");
            let mut j = i + 1;

            // Collect the potential dollar quote tag
            while j < chars.len() {
                let next_ch = chars[j];
                tag.push(next_ch);

                if next_ch == '$' {
                    // Found a complete dollar quote tag like $$ or $BODY$
                    in_dollar_quote = true;
                    dollar_tag = tag.clone();
                    i = j + 1; // Skip past the opening tag
                    break;
                } else if !next_ch.is_alphanumeric() && next_ch != '_' {
                    // Not a valid dollar quote tag
                    i += 1;
                    break;
                }
                j += 1;
            }

            if j >= chars.len() {
                // Reached end while building tag, just a regular $
                i += 1;
            }
        } else if in_dollar_quote && ch == '$' {
            // Check if we're at the end of a dollar quote
            let remaining_chars = &chars[i..];
            let remaining_str: String = remaining_chars.iter().collect();

            if remaining_str.starts_with(&dollar_tag) {
                // Found the closing dollar quote
                in_dollar_quote = false;
                i += dollar_tag.len(); // Skip past the closing tag
                dollar_tag.clear();
            } else {
                i += 1;
            }
        } else if ch == ';' && !in_dollar_quote && !in_single_quote {
            // Found a statement separator outside of quotes
            let byte_start = char_index_to_byte_index(&preprocessed, current_start);
            let byte_end = char_index_to_byte_index(&preprocessed, i);
            let raw_statement = preprocessed[byte_start..byte_end].trim();

            if !raw_statement.is_empty() && !is_comment_only(raw_statement) {
                statements.push(raw_statement.to_string());
            }
            current_start = i + 1;
            i += 1;
        } else {
            i += 1;
        }
    }

    // Don't forget the last statement
    if current_start < chars.len() {
        let byte_start = char_index_to_byte_index(&preprocessed, current_start);
        let raw_statement = preprocessed[byte_start..].trim();
        if !raw_statement.is_empty() && !is_comment_only(raw_statement) {
            statements.push(raw_statement.to_string());
        }
    }

    statements
}

/// Helper function to convert char index to byte index in a string
fn char_index_to_byte_index(s: &str, char_index: usize) -> usize {
    s.char_indices()
        .nth(char_index)
        .map(|(byte_index, _)| byte_index)
        .unwrap_or(s.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_split_simple_statements() {
        let sql = "SELECT 1; SELECT 2; SELECT 3;";
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 3);
        assert_eq!(statements[0], "SELECT 1");
        assert_eq!(statements[1], "SELECT 2");
        assert_eq!(statements[2], "SELECT 3");
    }

    #[test]
    fn test_split_statements_with_whitespace() {
        let sql = "  SELECT 1  ;  \n  SELECT 2  ;  ";
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0], "SELECT 1");
        assert_eq!(statements[1], "SELECT 2");
    }

    #[test]
    fn test_split_statements_with_single_quotes() {
        let sql = "INSERT INTO test VALUES ('text with ; semicolon'); SELECT 1;";
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert_eq!(
            statements[0],
            "INSERT INTO test VALUES ('text with ; semicolon')"
        );
        assert_eq!(statements[1], "SELECT 1");
    }

    #[test]
    fn test_split_statements_with_escaped_quotes() {
        let sql = "INSERT INTO test VALUES ('text with '' escaped quote'); SELECT 1;";
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert_eq!(
            statements[0],
            "INSERT INTO test VALUES ('text with '' escaped quote')"
        );
        assert_eq!(statements[1], "SELECT 1");
    }

    #[test]
    fn test_split_statements_with_dollar_quotes() {
        let sql = r#"
CREATE FUNCTION test() RETURNS TEXT AS $$
BEGIN
    RETURN 'text with ; semicolon';
END;
$$ LANGUAGE plpgsql;

SELECT 1;"#;
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert!(statements[0].starts_with("CREATE FUNCTION"));
        assert_eq!(statements[1], "SELECT 1");
    }

    #[test]
    fn test_split_statements_with_named_dollar_quotes() {
        let sql = r#"
CREATE FUNCTION test() RETURNS TEXT AS $BODY$
BEGIN
    RETURN 'text with ; semicolon';
END;
$BODY$ LANGUAGE plpgsql;

SELECT 1;"#;
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert!(statements[0].starts_with("CREATE FUNCTION"));
        assert_eq!(statements[1], "SELECT 1");
    }

    #[test]
    fn test_split_empty_and_comment_only_statements() {
        let sql = "SELECT 1;; -- just comment\n; SELECT 2;";
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0], "SELECT 1");
        assert_eq!(statements[1], "SELECT 2");
    }

    #[test]
    fn test_split_no_trailing_semicolon() {
        let sql = "SELECT 1; SELECT 2";
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert_eq!(statements[0], "SELECT 1");
        assert_eq!(statements[1], "SELECT 2");
    }

    #[test]
    fn test_split_statements_edge_cases() {
        // Empty string
        let statements = split_sql_statements("");
        assert_eq!(statements.len(), 0);

        // Only whitespace
        let statements = split_sql_statements("   \n  \t  ");
        assert_eq!(statements.len(), 0);

        // Only comments
        let statements = split_sql_statements("-- comment\n/* block comment */");
        assert_eq!(statements.len(), 0);
    }

    #[test]
    fn test_sql_line_comments_with_quotes() {
        // REGRESSION TEST: Single quotes in SQL line comments should be ignored
        let sql = r#"CREATE TABLE test (
    id INT NOT NULL, -- Don't process this quote
    name TEXT
);
SELECT 1;"#;
        let statements = split_sql_statements(sql);
        assert_eq!(statements.len(), 2);
        assert!(statements[0].starts_with("CREATE TABLE"));
        assert_eq!(statements[1], "SELECT 1");
    }

    #[test]
    fn test_is_comment_only() {
        assert!(is_comment_only(""));
        assert!(is_comment_only("  \t  "));
        assert!(is_comment_only("-- comment"));
        assert!(is_comment_only("  -- comment with spaces"));
        assert!(is_comment_only("/* block comment */"));
        assert!(is_comment_only("  /* block comment */  "));

        assert!(!is_comment_only("SELECT 1"));
        assert!(!is_comment_only("-- comment\nSELECT 1"));
        assert!(!is_comment_only("/* comment */ SELECT 1"));
    }
}
