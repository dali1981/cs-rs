//! IV bounds for surface construction

/// Central IV validator
#[derive(Debug, Clone, Copy)]
pub struct IVValidator {
    pub min_iv: f64,
    pub max_iv: f64,
}

impl IVValidator {
    /// Bounds an IV must satisfy to enter a surface
    pub const DEFAULT_MIN_IV: f64 = 0.01;
    pub const DEFAULT_MAX_IV: f64 = 5.0;

    /// Create validator with default bounds (0.01 to 5.0)
    pub fn default() -> Self {
        Self {
            min_iv: Self::DEFAULT_MIN_IV,
            max_iv: Self::DEFAULT_MAX_IV,
        }
    }

    /// Check if IV is within bounds
    pub fn is_valid(&self, iv: f64) -> bool {
        iv >= self.min_iv && iv <= self.max_iv
    }
}

impl Default for IVValidator {
    fn default() -> Self {
        Self::default()
    }
}

/// Validate IV for surface construction (accepts values in bounds)
pub fn validate_iv_for_surface(iv: f64) -> bool {
    IVValidator::default().is_valid(iv)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_bounds() {
        let validator = IVValidator::default();
        assert_eq!(validator.min_iv, 0.01);
        assert_eq!(validator.max_iv, 5.0);
    }

    #[test]
    fn test_is_valid() {
        let validator = IVValidator::default();
        assert!(validator.is_valid(0.25));
        assert!(!validator.is_valid(0.005));
        assert!(!validator.is_valid(6.0));
    }
}
