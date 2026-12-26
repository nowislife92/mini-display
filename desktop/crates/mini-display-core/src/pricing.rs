// Derived from CodexBar (MIT, (c) 2026 Peter Steinberger), Vendored/CostUsage/CostUsagePricing.swift
//! Bundled API list prices, USD per million tokens. No online price lookups.
pub(crate) const PRICE_TABLE_VERSION: u32 = 2;

fn rates(name: &str, ts: i64, long: bool) -> Option<[f64; 4]> {
    let before = ts < 1_773_360_000;
    // Input, cached input, output, short cache write.
    let (i, c, o, w, extended) = match name {
        "claude-fable-5-1" => (10., 0.25, 50., 12.5, false),
        "claude-fable-5-2" => (8., 0.2, 40., 10., false),
        "claude-opus-5-5" | "claude-opus-5-6" => (4., 0.2, 20., 5., false),
        "claude-sonnet-5-5" | "claude-sonnet-5-6" => (2., 0.1, 10., 2.5, false),
        "claude-haiku-5-5" if long => (0.5, 0.05, 2.5, 0.625, false),
        "claude-haiku-5-5" => (0.1, 0.01, 0.5, 0.125, false),
        "claude-fable-5" | "claude-mythos-5" => (10., 1., 50., 12.5, false),
        "claude-mythos-5-1" => (10., 0.25, 50., 12.5, false),
        "claude-mythos-5-2" => (8., 0.2, 40., 10., false),
        "claude-opus-4-5" | "claude-opus-4-6" | "claude-opus-4-7" | "claude-opus-4-8" => {
            (5., 0.5, 25., 6.25, before && name.ends_with("-6"))
        }
        "claude-opus-4-1" | "claude-opus-4-20250514" => (15., 1.5, 75., 18.75, false),
        "claude-sonnet-4-5" | "claude-sonnet-4-6" | "claude-sonnet-4-20250514" => {
            (3., 0.30, 15., 3.75, before || !name.ends_with("-6"))
        }
        "claude-haiku-4-5" => (1., 0.1, 5., 1.25, false),
        "gpt-5" | "gpt-5-codex" | "gpt-5.1" | "gpt-5.1-codex" | "gpt-5.1-codex-max" => (1.25, 0.125, 10., 1.25, false),
        "gpt-5-mini" | "gpt-5.1-codex-mini" => (0.25, 0.025, 2., 0.25, false),
        "gpt-5-nano" => (0.05, 0.005, 0.4, 0.05, false),
        "gpt-5-pro" => (15., 15., 120., 15., false),
        "gpt-5.2" | "gpt-5.2-codex" | "gpt-5.3-codex" => (1.75, 0.175, 14., 1.75, false),
        "gpt-5.2-pro" => (21., 21., 168., 21., false),
        "gpt-5.3-codex-spark" => (0., 0., 0., 0., false),
        "gpt-5.4" => (2.5, 0.25, 15., 2.5, true),
        "gpt-5.4-mini" => (0.75, 0.075, 4.5, 0.75, false),
        "gpt-5.4-nano" => (0.2, 0.02, 1.25, 0.2, false),
        "gpt-5.4-pro" | "gpt-5.5-pro" => (30., 30., 180., 30., true),
        "gpt-5.5" => (5., 0.5, 30., 5., true),
        "gpt-5.6-sol" if ts < 1787270400 => (5., 0.5, 30., 6.25, true),
        "gpt-5.6-sol" => (4., 0.4, 20., 5., true),
        "gpt-5.6-terra" if ts < 1785369600 => (2.5, 0.25, 15., 3.125, true),
        "gpt-5.6-terra" => (2., 0.2, 12., 2.5, true),
        "gpt-5.6-luna" if ts < 1785369600 => (1., 0.1, 6., 1.25, true),
        "gpt-5.6-luna" => (0.2, 0.02, 1.2, 0.25, true),
        "gpt-5.6-cyber" => (12.5, 1.25, 75., 15.625, false),
        "gpt-5.5-cyber" => (12.5, 1.25, 75., 12.5, false),
        "gpt-6-astra" => (10., 1., 50., 12.5, true),
        "gpt-6.1-sol" | "gpt-6.2-sol" => (2., 0.1, 10., 2.5, true),
        "gpt-6.1-terra" => (1., 0.05, 5., 1.25, true),
        "gpt-6-sol" => (2., 0.2, 10., 2.5, true),
        "gpt-6-luna" => (0.1, 0.01, 0.5, 0.125, true),
        "gpt-6.2-astra" | "gpt-6.3-astra" => (8., 0.4, 40., 10., true),
        _ => return None,
    };
    Some(if extended && long { [i * 2., c * 2., o * 1.5, w * 2.] } else { [i, c, o, w] })
}
pub(crate) fn normalize(raw: &str) -> String {
    let s = raw.trim();
    let s = s.strip_prefix("openai/").unwrap_or(s);
    let mut name = match s {
        "gpt-5.6" | "gpt-daybreak-blue-latest" => "gpt-5.6-sol",
        "gpt-reserve" => "gpt-5.6-luna",
        "gpt-daybreak-red-latest" => "gpt-5.6-cyber",
        _ => s.rsplit('.').next().filter(|t| t.starts_with("claude-")).unwrap_or(s),
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    if let Some((base, version)) = name.rsplit_once("-v") {
        if version.split_once(':').is_some_and(|(a, b)| digits(a) && digits(b)) {
            name = base;
        }
    }
    let date = if name.starts_with("claude-") { 8 } else { 10 };
    if let Some((base, suffix)) = name.split_at_checked(name.len().saturating_sub(date + 1)) {
        if suffix.starts_with('-') && digits(&suffix[1..].replace('-', "")) && rates(base, 0, false).is_some() {
            name = base;
        }
    }
    name.to_owned()
}
pub(crate) fn price(model: &str, ts: i64, codex: bool, [input, cached, output, write, hour]: [u64; 5]) -> Option<f64> {
    let long = if codex {
        input > 272_000
    } else {
        input.saturating_add(cached).saturating_add(write) > if model == "claude-haiku-5-5" { 100_000 } else { 200_000 }
    };
    let [i, c, o, w] = rates(model, ts, long)?;
    let cached = if codex { cached.min(input) } else { cached };
    let fresh = if codex { input - cached } else { input };
    let hour = hour.min(write);
    Some(
        (fresh as f64 * i + cached as f64 * c + output as f64 * o + (write - hour) as f64 * w + hour as f64 * 2. * i)
            / 1e6,
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tariffs() {
        assert_eq!(normalize("us.anthropic.claude-opus-4-6-20260205-v1:0"), "claude-opus-4-6");
        assert_eq!(normalize("openai/gpt-6.3-astra-2026-10-02"), "gpt-6.3-astra");
        assert_eq!(price("claude-opus-4-6", 0, false, [1_000_000, 0, 0, 0, 0]), Some(10.));
        assert_eq!(price("claude-opus-4-6", 1_800_000_000, false, [0, 0, 0, 1_000_000, 1_000_000]), Some(10.));
        assert_eq!(price("gpt-6.3-astra", 0, true, [1_000_000, 500_000, 0, 0, 0]), Some(8.4));
        assert_eq!(price("claude-opus-5-6", 0, false, [1_000_000; 5]), Some(32.2));
        assert_eq!(price("claude-sonnet-5-6", 0, false, [1_000_000; 5]), Some(16.1));
        assert_eq!(price("unknown", 0, true, [1; 5]), None);
    }
}
