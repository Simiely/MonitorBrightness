#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct OpResult {
    pub ok: Vec<u32>,
    pub errs: Vec<(i32, String)>,
    pub restored: Vec<String>,
}

impl OpResult {
    pub fn success(&self) -> bool {
        !self.ok.is_empty() || self.errs.is_empty()
    }
}
