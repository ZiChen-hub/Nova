//! Tags públicas do Nova. Formato atual: vMAJOR.MINOR (ex.: v1.0, v1.1).
//! Regra de incremento: a cada modificação com N correções, +0.1*N (N<5) ou +0.2*N (N>=5).
//! O formato antigo build-N continua aceito para não quebrar comparações com versões antigas.
//! Um espelho atrasado nunca deve oferecer um downgrade.

/// Número comparável da versão: v<maj>.<min> -> maj * 1_000_000 + min; build-N -> N.
pub fn build(tag: &str) -> Option<u64> {
    let t = tag.trim();
    if let Some(rest) = t.strip_prefix('v') {
        let (a, b) = rest.split_once('.')?;
        if a.is_empty() || b.is_empty() || !a.bytes().all(|c| c.is_ascii_digit()) || !b.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        let major: u64 = a.parse().ok()?;
        let minor: u64 = b.parse().ok()?;
        if minor >= 1_000_000 {
            return None;
        }
        return major.checked_mul(1_000_000)?.checked_add(minor);
    }
    let n = t.strip_prefix("build-")?;
    if n.is_empty() || !n.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}

pub fn newer(candidate: &str, installed: &str) -> bool {
    matches!((build(candidate), build(installed)), (Some(next), Some(now)) if next > now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_versions_numerically() {
        assert!(newer("v1.1", "v1.0"));
        assert!(newer("v1.2", "v1.1"));
        assert!(newer("v2.0", "v1.9"));
        assert!(newer("v1.10", "v1.9"));
        assert!(newer("v10.0", "v9.9"));
        assert!(!newer("v1.0", "v1.0"));
        assert!(!newer("v1.0", "v1.1"));
        // old build-N tags still compare as before
        assert!(newer("build-100", "build-99"));
        assert!(!newer("build-69", "build-70"));
        assert!(!newer("build-70", "build-70"));
        assert!(!newer("build-070", "build-70"));
    }

    #[test]
    fn malformed_versions_are_not_updates() {
        for tag in ["", "1.0", "v1", "v1.", "v.1", "v1.x", "v1.0rc", "v1.0.1", "V1.0", "v18446744073709551616.0", "build-", "build-+1", "build-80rc"] {
            assert!(!newer(tag, "v1.0"), "should reject as candidate: {tag}");
            assert!(!newer("v1.0", tag), "should reject as installed: {tag}");
        }
    }
}
