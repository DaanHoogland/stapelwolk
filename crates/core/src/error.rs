// SPDX-License-Identifier: Apache-2.0

use std::fmt;

/// The `errorcode` values CloudStack returns in API error responses. They double as the HTTP
/// status of the response.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ApiErrorCode {
    /// 400
    BadRequest,
    /// 401
    Unauthorized,
    /// 511: credentials accepted, second factor still required.
    Unauthorized2Fa,
    /// 405
    MethodNotAllowed,
    /// 430
    MalformedParameter,
    /// 431
    ParamError,
    /// 432
    UnsupportedAction,
    /// 429
    ApiLimitExceeded,
    /// 503
    ServiceUnavailable,
    /// 530
    InternalError,
    /// 531
    AccountError,
    /// 532
    AccountResourceLimit,
    /// 533
    InsufficientCapacity,
    /// 534
    ResourceUnavailable,
    /// 535
    ResourceAllocation,
    /// 536
    ResourceInUse,
    /// 537
    NetworkRuleConflict,
}

impl ApiErrorCode {
    /// The numeric code, as CloudStack's `ApiErrorCode` defines it.
    pub const fn code(self) -> u16 {
        match self {
            Self::BadRequest => 400,
            Self::Unauthorized => 401,
            Self::Unauthorized2Fa => 511,
            Self::MethodNotAllowed => 405,
            Self::MalformedParameter => 430,
            Self::ParamError => 431,
            Self::UnsupportedAction => 432,
            Self::ApiLimitExceeded => 429,
            Self::ServiceUnavailable => 503,
            Self::InternalError => 530,
            Self::AccountError => 531,
            Self::AccountResourceLimit => 532,
            Self::InsufficientCapacity => 533,
            Self::ResourceUnavailable => 534,
            Self::ResourceAllocation => 535,
            Self::ResourceInUse => 536,
            Self::NetworkRuleConflict => 537,
        }
    }
}

/// CloudStack's `cserrorcode` for a `ServerApiException`, the exception most API errors are
/// reported through.
pub const CS_SERVER_API_EXCEPTION: u16 = 9999;
/// CloudStack's `cserrorcode` for an `InvalidParameterValueException` reported as is.
pub const CS_INVALID_PARAMETER_VALUE: u16 = 4350;

/// An error that can be reported to an API client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CsError {
    /// The API error code.
    pub code: ApiErrorCode,
    /// The text shown to the client as `errortext`.
    pub text: String,
    /// `cserrorcode`: identifies the Java exception class CloudStack would have thrown
    /// (`CSExceptionErrorCode`).
    pub cs_code: u16,
}

impl CsError {
    /// Creates an error with the given code and client-facing text, reported as a
    /// `ServerApiException`.
    pub fn new(code: ApiErrorCode, text: impl Into<String>) -> Self {
        Self {
            code,
            text: text.into(),
            cs_code: CS_SERVER_API_EXCEPTION,
        }
    }

    /// The same error with another `cserrorcode`.
    pub fn with_cs_code(mut self, cs_code: u16) -> Self {
        self.cs_code = cs_code;
        self
    }

    /// An `InvalidParameterValueException` that reaches the client unwrapped (431, 4350).
    pub fn invalid_parameter_value(text: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::ParamError, text).with_cs_code(CS_INVALID_PARAMETER_VALUE)
    }

    /// A parameter validation error (431).
    pub fn param(text: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::ParamError, text)
    }

    /// An internal error (530).
    pub fn internal(text: impl Into<String>) -> Self {
        Self::new(ApiErrorCode::InternalError, text)
    }
}

impl fmt::Display for CsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} ({})", self.text, self.code.code())
    }
}

impl std::error::Error for CsError {}

/// Result with [`CsError`].
pub type Result<T, E = CsError> = std::result::Result<T, E>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_match_cloudstack() {
        assert_eq!(ApiErrorCode::ParamError.code(), 431);
        assert_eq!(ApiErrorCode::Unauthorized2Fa.code(), 511);
        assert_eq!(CsError::internal("boom").to_string(), "boom (530)");
        assert_eq!(CsError::param("x").cs_code, 9999);
        assert_eq!(CsError::invalid_parameter_value("x").cs_code, 4350);
    }
}
