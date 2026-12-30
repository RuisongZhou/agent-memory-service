//! In-process provider contracts only. No transport, credentials or model defaults.
use anyhow::Result;
use std::time::Instant;

pub trait Embeddings: Send + Sync {
    /// A version change invalidates cached vectors even when the dimension is unchanged.
    fn version(&self) -> &str;
    fn embed(&self, texts: &[&str], deadline: Instant) -> Result<Vec<Vec<f32>>>;
}

pub struct Turn {
    pub question: String,
    pub answer: String,
}

pub struct Candidate {
    pub text: String,
    pub project: bool,
    pub evidence: String,
}

pub trait Formation: Send + Sync {
    fn summarize(&self, turns: &[Turn], explicit: &[String]) -> Result<Vec<Candidate>>;
    fn consolidate(&self, same_scope: &[Candidate], explicit: &[String]) -> Result<Vec<Candidate>>;
}
