//! The result of a batch, including work completed before an early return.
//! Only the ID and the reason category belong in a public issue draft.
use crate::error::{AppError, EasyedaError, KicadError};
use std::fmt;
use std::io::ErrorKind;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FailureKind {
    InvalidId,
    NotFound,
    MissingLibraryData,
    MissingFootprint,
    MissingModel,
    Timeout,
    Network,
    Service,
    Permission,
    AlreadyExists,
    File,
    InvalidData,
    Conversion,
    CadenceSetup,
    Unknown,
}

impl FailureKind {
    pub fn from_error(error: &AppError) -> Self {
        use AppError::*;
        use EasyedaError::*;
        match error {
            Easyeda(InvalidLcscId(_)) => Self::InvalidId,
            NoResults(_) | Easyeda(ComponentNotFound(_)) => Self::NotFound,
            MissingSymbolOrFootprint => Self::MissingLibraryData,
            MissingModelUuid => Self::MissingModel,
            Request(e) | Easyeda(ApiRequest(e)) if e.is_timeout() => Self::Timeout,
            Request(e) | Easyeda(ApiRequest(e)) => match e.status() {
                Some(status) => Self::http(status),
                None => Self::Network,
            },
            Easyeda(HttpStatus { status, .. }) => Self::http(*status),
            Easyeda(ApiResponse { .. }) => Self::Service,
            Io(e) | Kicad(KicadError::Io(e)) => match e.kind() {
                ErrorKind::PermissionDenied => Self::Permission,
                ErrorKind::AlreadyExists => Self::AlreadyExists,
                ErrorKind::TimedOut => Self::Timeout,
                _ if cfg!(windows) && e.raw_os_error() == Some(32) => Self::Permission,
                _ => Self::File,
            },
            InvalidResponse(message) if message.starts_with("no usable EasyEDA footprint") => {
                Self::MissingFootprint
            }
            Easyeda(InvalidData(message))
                if message.contains("download timed out")
                    || message.contains("download stalled") =>
            {
                Self::Timeout
            }
            InvalidResponse(_) | Json(_) | Easyeda(InvalidData(_) | JsonParse(_)) => {
                Self::InvalidData
            }
            Conversion(_) | Kicad(_) => Self::Conversion,
            // Some file operations and the per-part timeout add context as text.
            Other(message)
                if message.starts_with("Cadence tools not found")
                    || message.starts_with("Cadence SPB installation not found") =>
            {
                Self::CadenceSetup
            }
            Other(message)
                if message.starts_with("shared footprint ")
                    || message.starts_with("Capture task failed")
                    || message.starts_with("Allegro task failed") =>
            {
                Self::Conversion
            }
            Other(message) if message.contains(": gave up after ") => Self::Timeout,
            Other(message) if message.starts_with("no valid LCSC IDs") => Self::InvalidId,
            Other(message)
                if message.starts_with("merged output already exists")
                    || message.starts_with("KiCad library already exists") =>
            {
                Self::AlreadyExists
            }
            Other(message)
                if message.contains("is open in OrCAD Capture")
                    || message.contains("application locking this file")
                    || message.contains("Permission denied")
                    || message.contains("Access is denied")
                    || message.contains("read-only") =>
            {
                Self::Permission
            }
            _ => Self::Unknown,
        }
    }

    fn http(status: reqwest::StatusCode) -> Self {
        match status.as_u16() {
            408 | 504 => Self::Timeout,
            404 => Self::NotFound,
            _ => Self::Service,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Failure {
    // A task that failed to join has no trustworthy component ID.
    pub id: Option<String>,
    pub kind: FailureKind,
    detail: String,
}

impl Failure {
    fn new(id: Option<&str>, error: &AppError) -> Self {
        Self {
            id: id.map(str::to_owned),
            kind: FailureKind::from_error(error),
            detail: error.to_string(),
        }
    }

    /// The full local diagnostic for the failure. UI callers should not include this
    /// in externally shared issue drafts because it may contain paths or URLs.
    pub fn detail(&self) -> &str {
        &self.detail
    }
}

#[derive(Clone, Debug, Default)]
pub struct BatchReport {
    pub total: usize,
    pub skipped: usize,
    pub success: usize,
    pub failures: Vec<Failure>,
    // A setup or output error applies to the run, without blaming a part.
    pub error: Option<Failure>,
}

impl BatchReport {
    pub fn new(total: usize, skipped: usize) -> Self {
        Self {
            total,
            skipped,
            ..Self::default()
        }
    }

    pub fn record(&mut self, id: Option<&str>, error: &AppError) {
        self.failures.push(Failure::new(id, error));
    }

    pub fn failed(&self) -> usize {
        self.failures.len()
    }

    pub fn failed_ids(&self) -> impl Iterator<Item = &str> {
        self.failures.iter().filter_map(|f| f.id.as_deref())
    }

    pub fn completed(&self) -> usize {
        self.success + self.skipped + self.failed()
    }

    pub fn status(&self) -> &'static str {
        if self.error.is_some()
            || self.completed() < self.total
            || (self.failed() > 0 && self.success == 0)
        {
            "Failed"
        } else if self.failed() > 0 {
            "Completed with errors"
        } else {
            "Success"
        }
    }

    pub fn stopped(&mut self) -> AppError {
        AppError::Batch(Box::new(std::mem::take(self)))
    }

    pub fn interrupted(&mut self, error: AppError) -> AppError {
        self.error = Some(Failure::new(None, &error));
        self.stopped()
    }

    pub fn from_error(total: usize, error: AppError) -> Self {
        match error {
            AppError::Batch(report) => *report,
            other => Self {
                total,
                error: Some(Failure::new(None, &other)),
                ..Self::default()
            },
        }
    }
}

// Keep the full diagnostics in the local debug log.
impl fmt::Display for BatchReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Total: {} | Skipped: {} | Success: {} | Failed: {}",
            self.total,
            self.skipped,
            self.success,
            self.failed()
        )?;
        if let Some(error) = &self.error {
            write!(f, "\n{}", error.detail)?;
        }
        let ids = self.failed_ids().collect::<Vec<_>>();
        if !ids.is_empty() {
            write!(f, "\nFailed IDs: {}", ids.join(", "))?;
        }
        for failure in &self.failures {
            write!(
                f,
                "\n- {}: {}",
                failure.id.as_deref().unwrap_or("Task"),
                failure.detail
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_and_stopped_batches_keep_the_right_reason_for_each_attempted_part() {
        let mut report = BatchReport::new(4, 1);
        report.success = 1;
        report.record(Some("C12345"), &AppError::MissingModelUuid);
        report.record(
            Some("C12346"),
            &EasyedaError::ComponentNotFound("C99999".into()).into(),
        );
        assert_eq!(report.status(), "Completed with errors");
        assert_eq!(
            report.failed_ids().collect::<Vec<_>>(),
            ["C12345", "C12346"]
        );
        assert!(report.to_string().contains("C99999"));
        report.total = 5;
        let stopped = BatchReport::from_error(5, report.stopped());
        assert_eq!(stopped.status(), "Failed");
        assert_eq!(
            (
                stopped.success,
                stopped.skipped,
                stopped.failed(),
                stopped.completed()
            ),
            (1, 1, 2, 4)
        );
        assert_eq!(stopped.failures[0].kind, FailureKind::MissingModel);
        assert_eq!(stopped.failures[1].kind, FailureKind::NotFound);
        assert_eq!(
            stopped.failed_ids().collect::<Vec<_>>(),
            ["C12345", "C12346"]
        );
    }

    #[test]
    fn output_errors_do_not_turn_paths_into_part_numbers_or_erase_earlier_failures() {
        let mut report = BatchReport::new(3, 0);
        report.record(Some("C2040"), &AppError::MissingSymbolOrFootprint);
        let error = report.interrupted(AppError::Other(
            "KiCad library already exists: /temp/C12345/lib".into(),
        ));
        let stopped = BatchReport::from_error(3, error);
        assert_eq!(stopped.failed_ids().collect::<Vec<_>>(), ["C2040"]);
        assert_eq!(
            stopped.error.as_ref().unwrap().kind,
            FailureKind::AlreadyExists
        );
        assert_eq!(stopped.failures[0].kind, FailureKind::MissingLibraryData);

        let denied =
            BatchReport::from_error(5, std::io::Error::from(ErrorKind::PermissionDenied).into());
        assert_eq!(denied.status(), "Failed");
        assert_eq!(denied.failed(), 0);
        assert_eq!(denied.error.unwrap().kind, FailureKind::Permission);
    }
}
