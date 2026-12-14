use crate::Error;

/// Coefficient storage for a diffusion matrix with n states and m noise channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DiffusionLayout<'a> {
    /// All n*m coefficients in row-major order.
    #[default]
    Dense,
    /// Compressed sparse rows. The diffusion callback writes one coefficient
    /// per channel index and skips structural zeros. Empty rows are allowed.
    Csr {
        /// n+1 nondecreasing offsets from zero to channels.len().
        offsets: &'a [usize],
        /// Zero-based channel indices, strictly increasing within each row.
        channels: &'a [usize],
    },
}

impl DiffusionLayout<'_> {
    /// Validate dimensions and storage, returning the diffusion buffer length.
    pub fn entries(self, n: usize, m: usize) -> Result<usize, Error> {
        const LIMIT: usize = 1_000_000;
        if !(1..=LIMIT).contains(&n) || m > LIMIT {
            return Err(Error::InvalidConfig(
                "expected 1 to 1000000 states and at most 1000000 channels".into(),
            ));
        }
        match self {
            Self::Dense => {
                let len = n.saturating_mul(m);
                if len > LIMIT {
                    return Err(Error::InvalidConfig(
                        "expected at most 1000000 diffusion entries".into(),
                    ));
                }
                Ok(len)
            }
            Self::Csr { offsets, channels } => {
                if channels.len() > LIMIT
                    || offsets.len() != n + 1
                    || offsets[0] != 0
                    || offsets[n] != channels.len()
                    || offsets.windows(2).any(|p| p[0] > p[1])
                    || channels.iter().any(|&j| j >= m)
                    || offsets
                        .windows(2)
                        .any(|p| channels[p[0]..p[1]].windows(2).any(|q| q[0] >= q[1]))
                {
                    return Err(Error::InvalidConfig(
                        "invalid CSR diffusion structure or size".into(),
                    ));
                }
                Ok(channels.len())
            }
        }
    }

    pub(crate) fn apply(self, i: usize, values: &[f64], increments: &[f64]) -> f64 {
        match self {
            Self::Dense => {
                let m = increments.len();
                values[i * m..(i + 1) * m]
                    .iter()
                    .zip(increments)
                    .map(|(a, b)| a * b)
                    .sum()
            }
            Self::Csr { offsets, channels } => (offsets[i]..offsets[i + 1])
                .map(|k| values[k] * increments[channels[k]])
                .sum(),
        }
    }
}
