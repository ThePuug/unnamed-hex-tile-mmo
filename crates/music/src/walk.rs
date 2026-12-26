//! A piece as laid out in bars: its parts, each what its band plays and
//! how its lead tells the tune through it. What a bed is, how a telling
//! goes and where either changes are the piece's; this is where the voices
//! look them up.

/// A part as placed: its bars, and what plays through them.
pub struct Part<B, L> {
    pub bed: B,
    pub lead: L,
    pub a: u32,
    pub b: u32,
}

/// Consecutive parts under one lead, as bars.
pub struct Run<L> {
    pub lead: L,
    pub a: u32,
    pub b: u32,
}

/// Parts end to end from bar 0.
pub struct Walk<B, L> {
    pub parts: Vec<Part<B, L>>,
}

impl<B: Copy, L: Copy + PartialEq> Walk<B, L> {
    /// The part `bar` is in, past the end the last.
    pub fn at(&self, bar: u32) -> &Part<B, L> {
        self.parts.iter().find(|p| p.a <= bar && bar < p.b).unwrap_or(self.parts.last().unwrap())
    }

    pub fn bed_at(&self, bar: u32) -> B {
        self.at(bar).bed
    }

    pub fn bars(&self) -> u32 {
        self.parts.last().unwrap().b
    }

    /// The parts grouped by lead, so a tune runs on across the bed's
    /// steps.
    pub fn runs(&self) -> Vec<Run<L>> {
        let mut runs: Vec<Run<L>> = Vec::new();
        for p in &self.parts {
            match runs.last_mut() {
                Some(r) if r.lead == p.lead => r.b = p.b,
                _ => runs.push(Run { lead: p.lead, a: p.a, b: p.b }),
            }
        }
        runs
    }
}
