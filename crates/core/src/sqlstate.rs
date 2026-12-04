// Copyright 2026 Joseph Anthony Abbott III
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! SQLSTATE codes, and the trait that every error in the workspace implements.
//!
//! These two items live together because each depends on the other: [`SqlError`] exists to
//! report a [`SqlState`], and a [`SqlState`] is only ever reported through an error.

use std::fmt;

/// A SQLSTATE code: the five-character code, such as `42P01`, that PostgreSQL attaches to every
/// error.
///
/// Clients and drivers tell errors apart by this code, without reading the message, which may
/// change. hardshellDB reports PostgreSQL's code for each condition it shares with PostgreSQL
/// (ADR-0009, a PostgreSQL-flavored SQL subset with PostgreSQL's SQLSTATE codes), so a program
/// written for PostgreSQL can handle hardshellDB's errors the same way. The first two characters
/// name the class of the error, such as `22` for data exceptions and `42` for syntax errors and
/// access rule violations.
///
/// The only values are the associated constants, one for each code hardshellDB uses. Each
/// constant is named after PostgreSQL's condition name, in upper case: [`SqlState::IO_ERROR`] is
/// `58030`, whose condition name is `io_error`. Appendix A of PostgreSQL's documentation,
/// "PostgreSQL Error Codes", lists every code with its condition name.
///
/// # Examples
///
/// ```
/// use hardshell_core::SqlState;
///
/// let code = SqlState::UNDEFINED_TABLE;
/// assert_eq!(code.as_str(), "42P01");
/// assert_eq!(code.to_string(), "42P01");
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SqlState(&'static str);

impl SqlState {
    /// Makes a code from its five characters.
    ///
    /// Every constant calls this in a constant expression that the build always evaluates, so a
    /// malformed code fails the build instead of reaching a client.
    ///
    /// # Panics
    ///
    /// Panics if `code` isn't five characters, each an ASCII digit or an ASCII uppercase letter.
    const fn new(code: &'static str) -> SqlState {
        let bytes = code.as_bytes();
        assert!(bytes.len() == 5, "a SQLSTATE code has five characters");
        let mut i = 0;
        while i < bytes.len() {
            let byte = bytes[i];
            assert!(
                byte.is_ascii_digit() || byte.is_ascii_uppercase(),
                "a SQLSTATE code holds only digits and uppercase letters"
            );
            i += 1;
        }
        SqlState(code)
    }

    /// Returns the code's five characters, such as `"42P01"`.
    pub const fn as_str(&self) -> &'static str {
        self.0
    }
}

impl fmt::Display for SqlState {
    /// Writes the code's five characters, honoring the formatter's width and alignment.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.0)
    }
}

/// Defines one constant on `SqlState` for each code, and, in tests, the list `ALL` of every
/// constant with its name. Building both from one list means no constant can be left out of the
/// tests.
macro_rules! sqlstates {
    ($($(#[$doc:meta])* $name:ident = $code:literal;)*) => {
        impl SqlState {
            $(
                $(#[$doc])*
                pub const $name: SqlState = SqlState::new($code);
            )*
        }

        // Rust evaluates an associated constant only where code uses it, but evaluates every
        // free constant, even an unnamed one. Naming each code here makes every build check
        // every code, even the ones no code uses yet.
        const _: &[SqlState] = &[$(SqlState::$name),*];

        /// Every constant, with its name as written in the source, in the order defined.
        #[cfg(test)]
        const ALL: &[(&str, SqlState)] = &[$((stringify!($name), SqlState::$name),)*];
    };
}

// To add a code, copy its code and condition name from Appendix A of PostgreSQL's
// documentation, here and in `APPENDIX_A` in the tests below. Keep both lists sorted by code,
// with a comment for each class.
sqlstates! {
    // Class 08: connection exception.

    /// `08P01` (`protocol_violation`): a client broke the rules of the wire protocol, for
    /// example with a malformed message.
    PROTOCOL_VIOLATION = "08P01";

    // Class 0A: feature not supported.

    /// `0A000` (`feature_not_supported`): the statement uses a feature that hardshellDB doesn't
    /// support.
    FEATURE_NOT_SUPPORTED = "0A000";

    // Class 21: cardinality violation.

    /// `21000` (`cardinality_violation`): a query returned more rows than its context allows,
    /// such as a scalar subquery that returns two rows.
    CARDINALITY_VIOLATION = "21000";

    // Class 22: data exception.

    /// `22001` (`string_data_right_truncation`): a string is too long for its type, such as
    /// 11 characters stored in `VARCHAR(10)`.
    STRING_DATA_RIGHT_TRUNCATION = "22001";

    /// `22003` (`numeric_value_out_of_range`): a number doesn't fit its type, for example after
    /// an arithmetic overflow.
    NUMERIC_VALUE_OUT_OF_RANGE = "22003";

    /// `22004` (`null_value_not_allowed`): a `NULL` appeared where no `NULL` is allowed.
    NULL_VALUE_NOT_ALLOWED = "22004";

    /// `22007` (`invalid_datetime_format`): text isn't in a recognized date or time format.
    INVALID_DATETIME_FORMAT = "22007";

    /// `22008` (`datetime_field_overflow`): a date or time, or one of its fields, is out of
    /// range.
    DATETIME_FIELD_OVERFLOW = "22008";

    /// `22012` (`division_by_zero`): a division or modulo by zero.
    DIVISION_BY_ZERO = "22012";

    /// `22021` (`character_not_in_repertoire`): text isn't valid in the encoding, such as bytes
    /// that aren't valid UTF-8.
    CHARACTER_NOT_IN_REPERTOIRE = "22021";

    /// `22023` (`invalid_parameter_value`): a setting or an argument has a value it can't take.
    INVALID_PARAMETER_VALUE = "22023";

    /// `22P02` (`invalid_text_representation`): text can't be read as a value of the type, such
    /// as `'abc'` as an integer.
    INVALID_TEXT_REPRESENTATION = "22P02";

    /// `22P04` (`bad_copy_file_format`): data for `COPY` is malformed, such as a CSV field
    /// whose quote never closes.
    BAD_COPY_FILE_FORMAT = "22P04";

    // Class 23: integrity constraint violation.

    /// `23502` (`not_null_violation`): a row puts `NULL` in a `NOT NULL` column.
    NOT_NULL_VIOLATION = "23502";

    /// `23503` (`foreign_key_violation`): a row breaks a foreign key.
    FOREIGN_KEY_VIOLATION = "23503";

    /// `23505` (`unique_violation`): a row duplicates a key that must be unique.
    UNIQUE_VIOLATION = "23505";

    /// `23514` (`check_violation`): a row fails a `CHECK` constraint.
    CHECK_VIOLATION = "23514";

    // Class 25: invalid transaction state.

    /// `25006` (`read_only_sql_transaction`): a read-only transaction tried to write.
    READ_ONLY_SQL_TRANSACTION = "25006";

    /// `25P02` (`in_failed_sql_transaction`): a statement arrived in a transaction that already
    /// failed, before the transaction was rolled back.
    IN_FAILED_SQL_TRANSACTION = "25P02";

    /// `25P03` (`idle_in_transaction_session_timeout`): a session stayed idle inside a
    /// transaction longer than `idle_in_transaction_session_timeout` allows.
    IDLE_IN_TRANSACTION_SESSION_TIMEOUT = "25P03";

    // Class 28: invalid authorization specification.

    /// `28000` (`invalid_authorization_specification`): no rule allows the connection.
    INVALID_AUTHORIZATION_SPECIFICATION = "28000";

    /// `28P01` (`invalid_password`): password authentication failed.
    INVALID_PASSWORD = "28P01";

    // Class 2B: dependent privilege descriptors still exist.

    /// `2BP01` (`dependent_objects_still_exist`): an object can't be dropped because other
    /// objects depend on it.
    DEPENDENT_OBJECTS_STILL_EXIST = "2BP01";

    // Class 3D: invalid catalog name.

    /// `3D000` (`invalid_catalog_name`): the database doesn't exist.
    INVALID_CATALOG_NAME = "3D000";

    // Class 40: transaction rollback.

    /// `40001` (`serialization_failure`): the transaction conflicted with another one and was
    /// rolled back; running it again may succeed.
    SERIALIZATION_FAILURE = "40001";

    // Class 42: syntax error or access rule violation.

    /// `42501` (`insufficient_privilege`): the role lacks a privilege the statement needs.
    INSUFFICIENT_PRIVILEGE = "42501";

    /// `42601` (`syntax_error`): the statement's text isn't valid SQL.
    SYNTAX_ERROR = "42601";

    /// `42702` (`ambiguous_column`): a column name matches columns in more than one table.
    AMBIGUOUS_COLUMN = "42702";

    /// `42703` (`undefined_column`): the column doesn't exist.
    UNDEFINED_COLUMN = "42703";

    /// `42704` (`undefined_object`): a named object, such as a setting or a type, doesn't
    /// exist.
    UNDEFINED_OBJECT = "42704";

    /// `42804` (`datatype_mismatch`): an expression's type doesn't match the type its context
    /// requires.
    DATATYPE_MISMATCH = "42804";

    /// `42830` (`invalid_foreign_key`): a foreign key is malformed, for example because the
    /// referenced columns have no unique constraint.
    INVALID_FOREIGN_KEY = "42830";

    /// `42846` (`cannot_coerce`): no cast exists between the two types.
    CANNOT_COERCE = "42846";

    /// `42883` (`undefined_function`): no function or operator matches the name and argument
    /// types.
    UNDEFINED_FUNCTION = "42883";

    /// `42P01` (`undefined_table`): the table or view doesn't exist.
    UNDEFINED_TABLE = "42P01";

    /// `42P18` (`indeterminate_datatype`): a parameter's type can't be worked out from its
    /// context.
    INDETERMINATE_DATATYPE = "42P18";

    // Class 53: insufficient resources.

    /// `53200` (`out_of_memory`): an operation needs more memory than its limit allows.
    OUT_OF_MEMORY = "53200";

    /// `53300` (`too_many_connections`): the server is at its connection limit.
    TOO_MANY_CONNECTIONS = "53300";

    /// `53400` (`configuration_limit_exceeded`): a limit set in the configuration was
    /// exceeded.
    CONFIGURATION_LIMIT_EXCEEDED = "53400";

    // Class 54: program limit exceeded.

    /// `54000` (`program_limit_exceeded`): a value or a statement is past one of the engine's
    /// fixed limits.
    PROGRAM_LIMIT_EXCEEDED = "54000";

    /// `54001` (`statement_too_complex`): a statement is too long or nested too deeply.
    STATEMENT_TOO_COMPLEX = "54001";

    // Class 55: object not in prerequisite state.

    /// `55006` (`object_in_use`): the object is in use, such as a database with open
    /// connections that a statement tries to drop.
    OBJECT_IN_USE = "55006";

    /// `55P03` (`lock_not_available`): a lock couldn't be taken, because another holder has it.
    LOCK_NOT_AVAILABLE = "55P03";

    // Class 57: operator intervention.

    /// `57014` (`query_canceled`): the statement was canceled, or ran past its time limit.
    QUERY_CANCELED = "57014";

    /// `57P01` (`admin_shutdown`): the server is shutting down and ended the session.
    ADMIN_SHUTDOWN = "57P01";

    /// `57P03` (`cannot_connect_now`): the server can't accept connections at the moment, for
    /// example while it shuts down.
    CANNOT_CONNECT_NOW = "57P03";

    // Class 58: system error (errors outside the engine itself).

    /// `58030` (`io_error`): the operating system reported a file input or output error.
    IO_ERROR = "58030";

    // Class XX: internal error.

    /// `XX001` (`data_corrupted`): stored data is damaged, such as a page whose checksum
    /// doesn't match its contents.
    DATA_CORRUPTED = "XX001";
}

/// The trait that every error enum in the hardshellDB workspace implements, to report its
/// [`SqlState`].
///
/// Every crate in the workspace has one error enum, and that enum follows these rules, so
/// errors from every layer look and behave alike:
///
/// - Its [`Display`](fmt::Display) is one line, in lowercase, with no trailing period, such as
///   `failed to read page 7`. Callers join an error and its sources with `: ` into one line, as
///   in `failed to read page 7: permission denied`.
/// - A variant that wraps another error keeps it and returns it from
///   [`source`](std::error::Error::source). Its own message adds the context the inner error
///   lacks, such as a page number or a byte position, and doesn't repeat the inner message,
///   which the caller adds when it joins them.
/// - Its [`sqlstate`](SqlError::sqlstate) reports a code for every variant, from the
///   constants on [`SqlState`].
///
/// # Examples
///
/// An error enum for a crate that reads pages from a file:
///
/// ```
/// use std::error::Error;
/// use std::{fmt, io};
///
/// use hardshell_core::{SqlError, SqlState};
///
/// /// The errors of reading a page.
/// #[derive(Debug)]
/// #[non_exhaustive]
/// pub enum PageError {
///     /// Reading the page from the file failed.
///     Read { page: u64, source: io::Error },
///     /// The page's checksum doesn't match its contents.
///     Checksum { page: u64 },
/// }
///
/// impl fmt::Display for PageError {
///     fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         match self {
///             PageError::Read { page, .. } => write!(f, "failed to read page {page}"),
///             PageError::Checksum { page } => write!(f, "page {page} failed its checksum"),
///         }
///     }
/// }
///
/// impl Error for PageError {
///     fn source(&self) -> Option<&(dyn Error + 'static)> {
///         match self {
///             PageError::Read { source, .. } => Some(source),
///             PageError::Checksum { .. } => None,
///         }
///     }
/// }
///
/// impl SqlError for PageError {
///     fn sqlstate(&self) -> SqlState {
///         match self {
///             PageError::Read { .. } => SqlState::IO_ERROR,
///             PageError::Checksum { .. } => SqlState::DATA_CORRUPTED,
///         }
///     }
/// }
///
/// let err = PageError::Read { page: 7, source: io::Error::from(io::ErrorKind::PermissionDenied) };
/// assert_eq!(err.to_string(), "failed to read page 7");
/// assert_eq!(err.sqlstate(), SqlState::IO_ERROR);
/// assert!(err.source().is_some());
/// ```
pub trait SqlError: std::error::Error {
    /// Returns the SQLSTATE code that reports this error to clients.
    fn sqlstate(&self) -> SqlState;
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::error::Error;
    use std::{fmt, io};

    use super::{ALL, SqlError, SqlState};

    /// The codes hardshellDB uses, with their condition names, as Table A.1 in Appendix A of
    /// PostgreSQL 19.0's documentation ("PostgreSQL Error Codes") lists them. This list is typed
    /// separately from the constants, so a mistake in either one fails the tests.
    const APPENDIX_A: &[(&str, &str)] = &[
        ("08P01", "protocol_violation"),
        ("0A000", "feature_not_supported"),
        ("21000", "cardinality_violation"),
        ("22001", "string_data_right_truncation"),
        ("22003", "numeric_value_out_of_range"),
        ("22004", "null_value_not_allowed"),
        ("22007", "invalid_datetime_format"),
        ("22008", "datetime_field_overflow"),
        ("22012", "division_by_zero"),
        ("22021", "character_not_in_repertoire"),
        ("22023", "invalid_parameter_value"),
        ("22P02", "invalid_text_representation"),
        ("22P04", "bad_copy_file_format"),
        ("23502", "not_null_violation"),
        ("23503", "foreign_key_violation"),
        ("23505", "unique_violation"),
        ("23514", "check_violation"),
        ("25006", "read_only_sql_transaction"),
        ("25P02", "in_failed_sql_transaction"),
        ("25P03", "idle_in_transaction_session_timeout"),
        ("28000", "invalid_authorization_specification"),
        ("28P01", "invalid_password"),
        ("2BP01", "dependent_objects_still_exist"),
        ("3D000", "invalid_catalog_name"),
        ("40001", "serialization_failure"),
        ("42501", "insufficient_privilege"),
        ("42601", "syntax_error"),
        ("42702", "ambiguous_column"),
        ("42703", "undefined_column"),
        ("42704", "undefined_object"),
        ("42804", "datatype_mismatch"),
        ("42830", "invalid_foreign_key"),
        ("42846", "cannot_coerce"),
        ("42883", "undefined_function"),
        ("42P01", "undefined_table"),
        ("42P18", "indeterminate_datatype"),
        ("53200", "out_of_memory"),
        ("53300", "too_many_connections"),
        ("53400", "configuration_limit_exceeded"),
        ("54000", "program_limit_exceeded"),
        ("54001", "statement_too_complex"),
        ("55006", "object_in_use"),
        ("55P03", "lock_not_available"),
        ("57014", "query_canceled"),
        ("57P01", "admin_shutdown"),
        ("57P03", "cannot_connect_now"),
        ("58030", "io_error"),
        ("XX001", "data_corrupted"),
    ];

    #[test]
    fn codes_are_well_formed() {
        for &(name, code) in ALL {
            let text = code.as_str();
            assert_eq!(text.len(), 5, "{name} is {text:?}");
            assert!(
                text.bytes()
                    .all(|byte| byte.is_ascii_digit() || byte.is_ascii_uppercase()),
                "{name} is {text:?}"
            );
        }
    }

    #[test]
    fn codes_match_postgresql_appendix_a() {
        let constants: Vec<(String, &str)> = ALL
            .iter()
            .map(|&(name, code)| (name.to_ascii_lowercase(), code.as_str()))
            .collect();
        let appendix: Vec<(String, &str)> = APPENDIX_A
            .iter()
            .map(|&(code, name)| (name.to_owned(), code))
            .collect();
        assert_eq!(constants, appendix);
    }

    #[test]
    fn codes_are_sorted() {
        let codes: Vec<&str> = ALL.iter().map(|&(_, code)| code.as_str()).collect();
        let mut sorted = codes.clone();
        sorted.sort_unstable();
        assert_eq!(codes, sorted);
    }

    #[test]
    fn codes_and_names_are_unique() {
        let codes: HashSet<SqlState> = ALL.iter().map(|&(_, code)| code).collect();
        let names: HashSet<&str> = ALL.iter().map(|&(name, _)| name).collect();
        assert_eq!(codes.len(), ALL.len());
        assert_eq!(names.len(), ALL.len());
    }

    #[test]
    fn as_str_returns_the_code() {
        assert_eq!(SqlState::DATA_CORRUPTED.as_str(), "XX001");
        assert_eq!(SqlState::FEATURE_NOT_SUPPORTED.as_str(), "0A000");
    }

    #[test]
    fn display_writes_the_code() {
        assert_eq!(SqlState::UNDEFINED_TABLE.to_string(), "42P01");
    }

    #[test]
    fn display_honors_width_and_alignment() {
        assert_eq!(format!("{:>7}|", SqlState::IO_ERROR), "  58030|");
        assert_eq!(format!("{:<7}|", SqlState::IO_ERROR), "58030  |");
    }

    #[test]
    fn new_accepts_digits_and_uppercase_letters() {
        assert_eq!(
            SqlState::new(std::hint::black_box("XX001")),
            SqlState::DATA_CORRUPTED
        );
    }

    #[test]
    #[should_panic(expected = "a SQLSTATE code has five characters")]
    fn new_rejects_four_characters() {
        let _ = SqlState::new(std::hint::black_box("XX00"));
    }

    #[test]
    #[should_panic(expected = "a SQLSTATE code has five characters")]
    fn new_rejects_six_characters() {
        let _ = SqlState::new(std::hint::black_box("XX0011"));
    }

    #[test]
    #[should_panic(expected = "a SQLSTATE code holds only digits and uppercase letters")]
    fn new_rejects_lowercase_letters() {
        let _ = SqlState::new(std::hint::black_box("xx001"));
    }

    #[test]
    #[should_panic(expected = "a SQLSTATE code holds only digits and uppercase letters")]
    fn new_rejects_punctuation() {
        let _ = SqlState::new(std::hint::black_box("XX-01"));
    }

    #[test]
    #[should_panic(expected = "a SQLSTATE code holds only digits and uppercase letters")]
    fn new_rejects_non_ascii_text() {
        // Five bytes, but the first two are one character, `É`, which isn't ASCII.
        let _ = SqlState::new(std::hint::black_box("\u{c9}001"));
    }

    /// An error enum that follows the pattern on [`SqlError`], with one variant that wraps a
    /// source and one that doesn't.
    #[derive(Debug)]
    enum PageError {
        Read { page: u64, source: io::Error },
        Checksum { page: u64 },
    }

    impl fmt::Display for PageError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                PageError::Read { page, .. } => write!(f, "failed to read page {page}"),
                PageError::Checksum { page } => write!(f, "page {page} failed its checksum"),
            }
        }
    }

    impl Error for PageError {
        fn source(&self) -> Option<&(dyn Error + 'static)> {
            match self {
                PageError::Read { source, .. } => Some(source),
                PageError::Checksum { .. } => None,
            }
        }
    }

    impl SqlError for PageError {
        fn sqlstate(&self) -> SqlState {
            match self {
                PageError::Read { .. } => SqlState::IO_ERROR,
                PageError::Checksum { .. } => SqlState::DATA_CORRUPTED,
            }
        }
    }

    fn read_error() -> PageError {
        PageError::Read {
            page: 7,
            source: io::Error::new(io::ErrorKind::PermissionDenied, "permission denied"),
        }
    }

    /// Joins an error and each of its sources with `: `, as the pattern on [`SqlError`] says
    /// callers do.
    fn joined(err: &dyn Error) -> String {
        let mut line = err.to_string();
        let mut next = err.source();
        while let Some(source) = next {
            line.push_str(": ");
            line.push_str(&source.to_string());
            next = source.source();
        }
        line
    }

    #[test]
    fn error_formats_as_one_lowercase_line() {
        assert_eq!(read_error().to_string(), "failed to read page 7");
        assert_eq!(
            PageError::Checksum { page: 3 }.to_string(),
            "page 3 failed its checksum"
        );
    }

    #[test]
    fn error_keeps_its_source() {
        let err = read_error();
        let source = err.source().unwrap().downcast_ref::<io::Error>().unwrap();
        assert_eq!(source.kind(), io::ErrorKind::PermissionDenied);
        assert!(PageError::Checksum { page: 3 }.source().is_none());
    }

    #[test]
    fn error_joins_with_its_source_into_one_line() {
        assert_eq!(
            joined(&read_error()),
            "failed to read page 7: permission denied"
        );
    }

    #[test]
    fn error_reports_its_sqlstate() {
        assert_eq!(read_error().sqlstate(), SqlState::IO_ERROR);
        assert_eq!(
            PageError::Checksum { page: 3 }.sqlstate(),
            SqlState::DATA_CORRUPTED
        );
    }

    #[test]
    fn error_reports_its_sqlstate_through_a_trait_object() {
        let errors: [Box<dyn SqlError>; 2] = [
            Box::new(read_error()),
            Box::new(PageError::Checksum { page: 3 }),
        ];
        let codes: Vec<&str> = errors.iter().map(|err| err.sqlstate().as_str()).collect();
        assert_eq!(codes, ["58030", "XX001"]);
    }
}
