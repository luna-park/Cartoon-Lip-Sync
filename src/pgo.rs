use crate::Pose;
use anyhow::{Context, Result, bail, ensure};
use std::str::Lines;

fn field<'a>(lines: &mut Lines<'a>) -> Result<&'a str> {
    Ok(lines.next().context("unexpected end of PGO")?.trim())
}
fn number(lines: &mut Lines<'_>) -> Result<usize> {
    Ok(field(lines)?.parse()?)
}

// PGO stores inclusive word ends and zero-based cue frames.
// Ignore the transcript: some tutorial files use legacy encodings.
pub fn parse(bytes: &[u8], frames: usize) -> Result<Vec<Pose>> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines();
    ensure!(field(&mut lines)? == "lipsync version 1", "expected PGO v1");
    field(&mut lines)?;
    ensure!(number(&mut lines)? == 24, "expected 24 fps");
    let length = number(&mut lines)?;
    ensure!(length.abs_diff(frames) <= 1, "PGO duration mismatch");
    let voices = number(&mut lines)?;
    let mut occupied = vec![false; frames];
    let mut poses = vec![Pose::Rest; frames];
    for _ in 0..voices {
        field(&mut lines)?;
        field(&mut lines)?;

        let mut next = 0;
        for _ in 0..number(&mut lines)? {
            field(&mut lines)?;
            let first = number(&mut lines)?;
            let last = number(&mut lines)?;
            ensure!(
                first <= last && last < frames,
                "invalid phrase bounds {first}..{last}"
            );
            for _ in 0..number(&mut lines)? {
                let word = field(&mut lines)?;
                let parts: Vec<_> = word.split_whitespace().collect();
                let [.., start, end, count] = parts.as_slice() else {
                    bail!("bad word header")
                };
                let start: usize = start.parse()?;
                let end: usize = end.parse()?;
                let count: usize = count.parse()?;
                ensure!(
                    parts.len() >= 4
                        && start >= next
                        && start >= first
                        && start <= end
                        && end <= last
                        && count > 0,
                    "invalid word {word}"
                );
                ensure!(!occupied[start..=end].contains(&true), "overlapping voices");
                occupied[start..=end].fill(true);
                let mut cursor = start;
                for i in 0..count {
                    let (at, name) = field(&mut lines)?.split_once(' ').context("bad cue")?;
                    let at: usize = at.parse()?;
                    ensure!(
                        at >= cursor && at <= end && (i != 0 || at == start),
                        "bad cue at {at} in {word}"
                    );
                    poses[at..=end].fill(Pose::from_name(name)?);
                    cursor = at + 1;
                }
                next = end + 1;
            }
        }
    }
    ensure!(
        occupied.contains(&true) && lines.all(|s| s.trim().is_empty()),
        "empty or trailing PGO data"
    );
    Ok(poses)
}
