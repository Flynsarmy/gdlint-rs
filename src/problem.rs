#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub name: String,
    pub description: String,
    pub line: usize,
    pub column: usize,
}

impl Problem {
    pub fn new(name: &str, description: impl Into<String>, line: usize, column: usize) -> Self {
        Self {
            name: name.to_string(),
            description: description.into(),
            line,
            column,
        }
    }
}
