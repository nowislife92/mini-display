//! Compare the application and bundled board versions.
use std::cmp::Ordering;
/// Compare versions numerically, with release candidates before final versions.
pub fn compare_versions(a: &str, b: &str) -> Ordering {
    fn split(v: &str) -> (Vec<u64>, Option<&str>) {
        let v = v.trim().trim_start_matches(['v', 'V']);
        let (core, pre) = match v.split_once(['-', '+']) {
            Some((c, p)) => (c, Some(p)),
            None => (v, None),
        };
        (core.split('.').map(|p| p.parse().unwrap_or(0)).collect(), pre)
    }
    let (ca, pa) = split(a);
    let (cb, pb) = split(b);
    let n = ca.len().max(cb.len());
    for i in 0..n {
        let x = ca.get(i).copied().unwrap_or(0);
        let y = cb.get(i).copied().unwrap_or(0);
        match x.cmp(&y) {
            Ordering::Equal => {}
            o => return o,
        }
    }
    match (pa, pb) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(x), Some(y)) => compare_pre(x, y),
    }
}

/// Semver pre-release order: dot-separated identifiers, numeric ones by
/// value (`rc.10` after `rc.9`), numeric before alphanumeric, fewer before
/// more when one is a prefix of the other.
fn compare_pre(a: &str, b: &str) -> Ordering {
    let mut xs = a.split('.');
    let mut ys = b.split('.');
    loop {
        let o = match (xs.next(), ys.next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => match (x.parse::<u64>(), y.parse::<u64>()) {
                (Ok(m), Ok(n)) => m.cmp(&n),
                (Ok(_), Err(_)) => Ordering::Less,
                (Err(_), Ok(_)) => Ordering::Greater,
                (Err(_), Err(_)) => x.cmp(y),
            },
        };
        if o != Ordering::Equal {
            return o;
        }
    }
}

/// True when `latest` is newer than `installed`.
pub fn is_newer(latest: &str, installed: &str) -> bool {
    compare_versions(latest, installed) == Ordering::Greater
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn versions() {
        assert!(is_newer("1.10.0", "1.9.9"));
        assert!(is_newer("v1.9.1", "1.9.0"));
        assert!(!is_newer("1.9.0", "v1.9.0"));
        assert!(is_newer("1.9.0", "1.9.0-rc1"));
        assert!(!is_newer("1.9.0-rc1", "1.9.0"));
        assert!(is_newer("2", "1.99.99"));
        assert!(is_newer("2.0.0-rc.10", "2.0.0-rc.9"));
        assert!(is_newer("2.0.0-rc.2", "v2.0.0-rc.1"));
        assert!(!is_newer("2.0.0-rc.2", "2.0.0-rc.2"));
        assert!(is_newer("2.0.0-rc.1", "2.0.0-beta.3"));
        assert!(is_newer("2.0.0-rc.1.1", "2.0.0-rc.1"));
    }
}
