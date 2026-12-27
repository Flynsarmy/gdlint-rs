use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_yaml::Value;

pub const PASCAL_CASE: &str = r"([A-Z][a-z0-9]*)+";
pub const SNAKE_CASE: &str = r"[a-z][a-z0-9]*(_[a-z0-9]+)*";
pub const UPPER_SNAKE_CASE: &str = r"[A-Z][A-Z0-9]*(_[A-Z0-9]+)*";

#[derive(Clone, Debug)]
pub struct Config {
    pub disable: Vec<String>,
    pub function_name: String,
    pub class_name: String,
    pub sub_class_name: String,
    pub signal_name: String,
    pub class_variable_name: String,
    pub class_load_variable_name: String,
    pub function_variable_name: String,
    pub function_preload_variable_name: String,
    pub function_argument_name: String,
    pub loop_variable_name: String,
    pub enum_name: String,
    pub enum_element_name: String,
    pub constant_name: String,
    pub load_constant_name: String,
    pub duplicated_load: Option<serde_yaml::Value>,
    pub expression_not_assigned: Option<serde_yaml::Value>,
    pub unnecessary_pass: Option<serde_yaml::Value>,
    pub unused_argument: Option<serde_yaml::Value>,
    pub comparison_with_itself: Option<serde_yaml::Value>,
    pub class_definitions_order: Vec<String>,
    pub max_returns: usize,
    pub max_public_methods: usize,
    pub function_arguments_number: usize,
    pub max_file_lines: usize,
    pub trailing_whitespace: Option<serde_yaml::Value>,
    pub max_line_length: usize,
    pub tab_characters: usize,
    pub mixed_tabs_and_spaces: Option<serde_yaml::Value>,
    pub excluded_directories: HashSet<String>,
    pub no_elif_return: Option<serde_yaml::Value>,
    pub no_else_return: Option<serde_yaml::Value>,
}

impl Default for Config {
    fn default() -> Self {
        let private_snake = format!("_?{}", SNAKE_CASE);
        let private_upper = format!("_?{}", UPPER_SNAKE_CASE);
        Self {
            disable: vec![],
            function_name: format!(r"(_on_{}(_[a-z0-9]+)*|{})", PASCAL_CASE, private_snake),
            class_name: PASCAL_CASE.to_string(),
            sub_class_name: format!("_?{}", PASCAL_CASE),
            signal_name: SNAKE_CASE.to_string(),
            class_variable_name: private_snake.clone(),
            class_load_variable_name: format!(r"({}|{})", PASCAL_CASE, private_snake),
            function_variable_name: SNAKE_CASE.to_string(),
            function_preload_variable_name: PASCAL_CASE.to_string(),
            function_argument_name: private_snake.clone(),
            loop_variable_name: private_snake,
            enum_name: PASCAL_CASE.to_string(),
            enum_element_name: UPPER_SNAKE_CASE.to_string(),
            constant_name: private_upper.clone(),
            load_constant_name: format!(r"({}|{})", PASCAL_CASE, private_upper),
            duplicated_load: None,
            expression_not_assigned: None,
            unnecessary_pass: None,
            unused_argument: None,
            comparison_with_itself: None,
            class_definitions_order: vec![
                "tools",
                "classnames",
                "extends",
                "docstrings",
                "signals",
                "enums",
                "consts",
                "staticvars",
                "exports",
                "pubvars",
                "prvvars",
                "onreadypubvars",
                "onreadyprvvars",
                "others",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            max_returns: 6,
            max_public_methods: 20,
            function_arguments_number: 10,
            max_file_lines: 1000,
            trailing_whitespace: None,
            max_line_length: 100,
            tab_characters: 1,
            mixed_tabs_and_spaces: None,
            excluded_directories: [".git".to_string()].into_iter().collect(),
            no_elif_return: None,
            no_else_return: None,
        }
    }
}

impl Config {
    pub fn is_disabled(&self, name: &str) -> bool {
        self.disable.iter().any(|d| d == name)
    }

    /// Serialize this config to deterministic YAML (matching the default config layout).
    pub fn to_yaml_string(&self) -> String {
        let value = config_to_yaml_value(self);
        serde_yaml::to_string(&value).unwrap_or_default()
    }
}

fn unwrap_tag_ref(mut value: &Value) -> &Value {
    while let Value::Tagged(tagged) = value {
        value = &tagged.value;
    }
    value
}

fn unwrap_tag_owned(mut value: Value) -> Value {
    while let Value::Tagged(tagged) = value {
        value = tagged.value;
    }
    value
}

fn yaml_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Sequence(_) => "list",
        Value::Mapping(_) => "map",
        Value::Tagged(tagged) => yaml_type(&tagged.value),
    }
}

fn as_string(key: &str, value: &Value) -> Result<String, String> {
    let value = unwrap_tag_ref(value);
    match value {
        Value::String(text) => Ok(text.clone()),
        other => Err(format!(
            "Config entry '{}' must be a string (found {})",
            key,
            yaml_type(other)
        )),
    }
}

fn as_string_list(key: &str, value: &Value) -> Result<Vec<String>, String> {
    let value = unwrap_tag_ref(value);
    match value {
        Value::Sequence(items) => items
            .iter()
            .map(|item| as_string(key, item))
            .collect::<Result<Vec<_>, _>>(),
        other => Err(format!(
            "Config entry '{}' must be a list of strings (found {})",
            key,
            yaml_type(other)
        )),
    }
}

fn as_usize(key: &str, value: &Value) -> Result<usize, String> {
    let value = unwrap_tag_ref(value);
    match value {
        Value::Number(number) => {
            if let Some(unsigned) = number.as_u64() {
                usize::try_from(unsigned).map_err(|_| {
                    format!("Config entry '{}' is out of range for this platform", key)
                })
            } else if let Some(signed) = number.as_i64() {
                if signed < 0 {
                    Err(format!(
                        "Config entry '{}' must be a non-negative integer (found {})",
                        key, signed
                    ))
                } else {
                    usize::try_from(signed as u64).map_err(|_| {
                        format!("Config entry '{}' is out of range for this platform", key)
                    })
                }
            } else {
                Err(format!(
                    "Config entry '{}' must be an integer (found {})",
                    key, number
                ))
            }
        }
        other => Err(format!(
            "Config entry '{}' must be an integer (found {})",
            key,
            yaml_type(other)
        )),
    }
}

fn as_excluded_directories(value: &Value) -> Result<HashSet<String>, String> {
    let value = unwrap_tag_ref(value);
    match value {
        Value::Sequence(items) => {
            let mut result = HashSet::new();
            for item in items {
                result.insert(as_string("excluded_directories", item)?);
            }
            Ok(result)
        }
        // PyYAML serializes a set as a YAML mapping (!!set) whose keys are the
        // set members; accept that representation as well as a plain list.
        Value::Mapping(mapping) => {
            let mut result = HashSet::new();
            for key in mapping.keys() {
                result.insert(as_string("excluded_directories", key)?);
            }
            Ok(result)
        }
        other => Err(format!(
            "Config entry 'excluded_directories' must be a list or set of strings (found {})",
            yaml_type(other)
        )),
    }
}

fn as_check_value(value: &Value) -> Option<Value> {
    let value = unwrap_tag_ref(value);
    if matches!(value, Value::Null) {
        None
    } else {
        Some(value.clone())
    }
}

fn parse_config_map(map: serde_yaml::Mapping) -> Result<Config, String> {
    let mut config = Config::default();
    for (key_value, value) in map {
        let key = match key_value {
            Value::String(key) => key,
            other => {
                return Err(format!(
                    "Config keys must be strings (found {})",
                    yaml_type(&other)
                ))
            }
        };
        match key.as_str() {
            "disable" => config.disable = as_string_list(&key, &value)?,
            "function-name" => config.function_name = as_string(&key, &value)?,
            "class-name" => config.class_name = as_string(&key, &value)?,
            "sub-class-name" => config.sub_class_name = as_string(&key, &value)?,
            "signal-name" => config.signal_name = as_string(&key, &value)?,
            "class-variable-name" => config.class_variable_name = as_string(&key, &value)?,
            "class-load-variable-name" => {
                config.class_load_variable_name = as_string(&key, &value)?
            }
            "function-variable-name" => config.function_variable_name = as_string(&key, &value)?,
            "function-preload-variable-name" => {
                config.function_preload_variable_name = as_string(&key, &value)?
            }
            "function-argument-name" => config.function_argument_name = as_string(&key, &value)?,
            "loop-variable-name" => config.loop_variable_name = as_string(&key, &value)?,
            "enum-name" => config.enum_name = as_string(&key, &value)?,
            "enum-element-name" => config.enum_element_name = as_string(&key, &value)?,
            "constant-name" => config.constant_name = as_string(&key, &value)?,
            "load-constant-name" => config.load_constant_name = as_string(&key, &value)?,
            "duplicated-load" => config.duplicated_load = as_check_value(&value),
            "expression-not-assigned" => config.expression_not_assigned = as_check_value(&value),
            "unnecessary-pass" => config.unnecessary_pass = as_check_value(&value),
            "unused-argument" => config.unused_argument = as_check_value(&value),
            "comparison-with-itself" => config.comparison_with_itself = as_check_value(&value),
            "class-definitions-order" => {
                config.class_definitions_order = as_string_list(&key, &value)?
            }
            "max-returns" => config.max_returns = as_usize(&key, &value)?,
            "max-public-methods" => config.max_public_methods = as_usize(&key, &value)?,
            "function-arguments-number" => {
                config.function_arguments_number = as_usize(&key, &value)?
            }
            "max-file-lines" => config.max_file_lines = as_usize(&key, &value)?,
            "trailing-whitespace" => config.trailing_whitespace = as_check_value(&value),
            "max-line-length" => config.max_line_length = as_usize(&key, &value)?,
            "tab-characters" => config.tab_characters = as_usize(&key, &value)?,
            "mixed-tabs-and-spaces" => config.mixed_tabs_and_spaces = as_check_value(&value),
            // The official option is spelled with an underscore, but accept the
            // hyphenated spelling too for convenience.
            "excluded_directories" | "excluded-directories" => {
                config.excluded_directories = as_excluded_directories(&value)?
            }
            "no-elif-return" => config.no_elif_return = as_check_value(&value),
            "no-else-return" => config.no_else_return = as_check_value(&value),
            // Unknown keys are accepted and ignored, matching gdtoolkit's
            // "add missing defaults" behavior.
            _ => {}
        }
    }
    Ok(config)
}

/// Parse a gdlintrc YAML document, starting from defaults and overriding only
/// the entries present in the document. Unknown keys are ignored.
pub fn from_yaml_str(s: &str) -> Result<Config, String> {
    let root: Value =
        serde_yaml::from_str(s).map_err(|error| format!("Failed to parse config: {}", error))?;
    let root = unwrap_tag_owned(root);
    match root {
        Value::Null => Ok(Config::default()),
        Value::Mapping(map) => parse_config_map(map),
        other => Err(format!(
            "Config root must be a mapping (found {})",
            yaml_type(&other)
        )),
    }
}

/// Search `start_dir` and its ancestors for `gdlintrc`, then `.gdlintrc`.
/// Files are checked with regular-file semantics (symlinks followed), like
/// Python's `os.path.isfile`.
pub fn find_config_file(start_dir: &Path) -> Option<PathBuf> {
    let mut search_dir = if start_dir.is_absolute() {
        start_dir.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(start_dir)
    };

    loop {
        for name in ["gdlintrc", ".gdlintrc"] {
            let candidate = search_dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        match search_dir.parent() {
            Some(parent) if parent != search_dir => {
                search_dir = parent.to_path_buf();
            }
            _ => break,
        }
    }
    None
}

/// Find and load a config file from `start_dir` upward, or return the default
/// config when none is found.
pub fn load_config(start_dir: &Path) -> Result<Config, String> {
    match find_config_file(start_dir) {
        Some(path) => {
            let contents = fs::read_to_string(&path).map_err(|error| {
                format!("Cannot read config file '{}': {}", path.display(), error)
            })?;
            from_yaml_str(&contents)
                .map_err(|error| format!("Invalid config file '{}': {}", path.display(), error))
        }
        None => Ok(Config::default()),
    }
}

fn insert_entry(map: &mut serde_yaml::Mapping, key: &str, value: Value) {
    map.insert(Value::String(key.to_string()), value);
}

fn option_to_yaml(value: &Option<Value>) -> Value {
    match value {
        Some(value) => value.clone(),
        None => Value::Null,
    }
}

fn config_to_yaml_value(config: &Config) -> Value {
    let mut map = serde_yaml::Mapping::new();
    insert_entry(
        &mut map,
        "disable",
        Value::Sequence(
            config
                .disable
                .iter()
                .map(|item| Value::String(item.clone()))
                .collect(),
        ),
    );
    insert_entry(
        &mut map,
        "function-name",
        Value::from(config.function_name.clone()),
    );
    insert_entry(
        &mut map,
        "class-name",
        Value::from(config.class_name.clone()),
    );
    insert_entry(
        &mut map,
        "sub-class-name",
        Value::from(config.sub_class_name.clone()),
    );
    insert_entry(
        &mut map,
        "signal-name",
        Value::from(config.signal_name.clone()),
    );
    insert_entry(
        &mut map,
        "class-variable-name",
        Value::from(config.class_variable_name.clone()),
    );
    insert_entry(
        &mut map,
        "class-load-variable-name",
        Value::from(config.class_load_variable_name.clone()),
    );
    insert_entry(
        &mut map,
        "function-variable-name",
        Value::from(config.function_variable_name.clone()),
    );
    insert_entry(
        &mut map,
        "function-preload-variable-name",
        Value::from(config.function_preload_variable_name.clone()),
    );
    insert_entry(
        &mut map,
        "function-argument-name",
        Value::from(config.function_argument_name.clone()),
    );
    insert_entry(
        &mut map,
        "loop-variable-name",
        Value::from(config.loop_variable_name.clone()),
    );
    insert_entry(&mut map, "enum-name", Value::from(config.enum_name.clone()));
    insert_entry(
        &mut map,
        "enum-element-name",
        Value::from(config.enum_element_name.clone()),
    );
    insert_entry(
        &mut map,
        "constant-name",
        Value::from(config.constant_name.clone()),
    );
    insert_entry(
        &mut map,
        "load-constant-name",
        Value::from(config.load_constant_name.clone()),
    );
    insert_entry(
        &mut map,
        "duplicated-load",
        option_to_yaml(&config.duplicated_load),
    );
    insert_entry(
        &mut map,
        "expression-not-assigned",
        option_to_yaml(&config.expression_not_assigned),
    );
    insert_entry(
        &mut map,
        "unnecessary-pass",
        option_to_yaml(&config.unnecessary_pass),
    );
    insert_entry(
        &mut map,
        "unused-argument",
        option_to_yaml(&config.unused_argument),
    );
    insert_entry(
        &mut map,
        "comparison-with-itself",
        option_to_yaml(&config.comparison_with_itself),
    );
    insert_entry(
        &mut map,
        "class-definitions-order",
        Value::Sequence(
            config
                .class_definitions_order
                .iter()
                .map(|item| Value::String(item.clone()))
                .collect(),
        ),
    );
    insert_entry(
        &mut map,
        "max-returns",
        Value::from(config.max_returns as u64),
    );
    insert_entry(
        &mut map,
        "max-public-methods",
        Value::from(config.max_public_methods as u64),
    );
    insert_entry(
        &mut map,
        "function-arguments-number",
        Value::from(config.function_arguments_number as u64),
    );
    insert_entry(
        &mut map,
        "max-file-lines",
        Value::from(config.max_file_lines as u64),
    );
    insert_entry(
        &mut map,
        "trailing-whitespace",
        option_to_yaml(&config.trailing_whitespace),
    );
    insert_entry(
        &mut map,
        "max-line-length",
        Value::from(config.max_line_length as u64),
    );
    insert_entry(
        &mut map,
        "tab-characters",
        Value::from(config.tab_characters as u64),
    );
    insert_entry(
        &mut map,
        "mixed-tabs-and-spaces",
        option_to_yaml(&config.mixed_tabs_and_spaces),
    );
    let mut excluded: Vec<String> = config.excluded_directories.iter().cloned().collect();
    excluded.sort();
    insert_entry(
        &mut map,
        "excluded_directories",
        Value::Sequence(excluded.into_iter().map(Value::String).collect()),
    );
    insert_entry(
        &mut map,
        "no-elif-return",
        option_to_yaml(&config.no_elif_return),
    );
    insert_entry(
        &mut map,
        "no-else-return",
        option_to_yaml(&config.no_else_return),
    );
    Value::Mapping(map)
}

/// Serialize the default configuration to deterministic YAML.
pub fn dump_default_yaml() -> String {
    config_to_yaml_value(&Config::default())
        .as_mapping()
        .map(|mapping| serde_yaml::to_string(&Value::Mapping(mapping.clone())).unwrap_or_default())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_yaml_round_trips() {
        let yaml = dump_default_yaml();
        let parsed = from_yaml_str(&yaml).expect("default yaml should parse");
        assert_eq!(parsed.disable, Vec::<String>::new());
        assert_eq!(parsed.max_line_length, 100);
        assert_eq!(parsed.max_file_lines, 1000);
        assert_eq!(parsed.tab_characters, 1);
        assert_eq!(parsed.max_returns, 6);
        assert_eq!(parsed.max_public_methods, 20);
        assert_eq!(parsed.function_arguments_number, 10);
        assert_eq!(parsed.function_name, Config::default().function_name);
        assert_eq!(
            parsed.excluded_directories,
            Config::default().excluded_directories
        );
        assert_eq!(
            parsed.class_definitions_order,
            Config::default().class_definitions_order
        );
    }

    #[test]
    fn partial_override_keeps_defaults_and_accepts_unknown() {
        let yaml = r#"
max-line-length: 80
disable:
  - max-line-length
  - trailing-whitespace
excluded_directories: [.git, build]
unknown-key: whatever
trailing-whitespace:
"#;
        let config = from_yaml_str(yaml).unwrap();
        assert_eq!(config.max_line_length, 80);
        assert_eq!(config.max_file_lines, 1000);
        assert_eq!(
            config.disable,
            vec!["max-line-length", "trailing-whitespace"]
        );
        assert_eq!(
            config.excluded_directories,
            [".git".to_string(), "build".to_string()]
                .into_iter()
                .collect()
        );
        assert!(config.trailing_whitespace.is_none());
        assert_eq!(config.function_name, Config::default().function_name);
    }

    #[test]
    fn parses_yaml_set_for_excluded_directories() {
        let yaml = "excluded_directories: !!set\n  .git: null\n  build: null\n";
        let config = from_yaml_str(yaml).unwrap();
        assert_eq!(config.excluded_directories.len(), 2);
        assert!(config.excluded_directories.contains(".git"));
        assert!(config.excluded_directories.contains("build"));
    }

    #[test]
    fn check_entries_can_be_non_null() {
        let yaml = "duplicated-load: true\nunnecessary-pass: null\n";
        let config = from_yaml_str(yaml).unwrap();
        assert!(config.duplicated_load.is_some());
        assert!(config.unnecessary_pass.is_none());
    }
}
