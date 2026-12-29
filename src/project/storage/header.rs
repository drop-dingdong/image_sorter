//! 完整解码失败时仍需保护已读到的工程 ID 和版本。逐字段核验，防止文件
//! 后半段的语法错误或截断使前面的身份信息丢失。正常打开不走这条路径。
use super::{Error, MAX_VERSION, ProjectId, Result, named};
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};
use std::fmt;
use std::io;

enum Level {
    Default,
    Named(ProjectId),
    Arrangement,
}

struct Check<'a> {
    level: Level,
    conflict: &'a mut Option<Error>,
}

impl<'de> DeserializeSeed<'de> for Check<'_> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, d: D) -> std::result::Result<(), D::Error> {
        d.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for Check<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a project record")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> std::result::Result<(), M::Error> {
        while let Some(key) = map.next_key::<String>()? {
            match (&self.level, key.as_str()) {
                (Level::Default, "format_version") => {
                    *self.conflict = Some(
                        io::Error::other("Unexpected named project in a default record slot")
                            .into(),
                    );
                }
                (Level::Named(_), "version") => {
                    *self.conflict = Some(named::invalid(
                        "Unexpected default record in named project storage",
                    ));
                }
                (Level::Named(_), "format_version") => {
                    let v = map.next_value::<u64>()?;
                    if v != named::FORMAT {
                        *self.conflict = Some(Error::NamedVersion(v));
                    }
                }
                (Level::Named(id), "id") => {
                    if ProjectId::parse_named(&map.next_value::<String>()?) != Some(*id) {
                        *self.conflict = Some(named::invalid(
                            "Project ID does not match the record filename",
                        ));
                    }
                }
                (Level::Named(_), "project") => map.next_value_seed(Check {
                    level: Level::Arrangement,
                    conflict: self.conflict,
                })?,
                (Level::Arrangement | Level::Default, "version") => {
                    let v = map.next_value::<u64>()?;
                    if v > MAX_VERSION || (v == 0 && matches!(self.level, Level::Arrangement)) {
                        *self.conflict = Some(Error::Version(v));
                    }
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
            if self.conflict.is_some() {
                break;
            }
        }
        Ok(())
    }
}

pub(super) fn check_header(id: ProjectId, bytes: &[u8]) -> Result<()> {
    let mut conflict = None;
    let check = Check {
        level: match id {
            ProjectId::Default => Level::Default,
            _ => Level::Named(id),
        },
        conflict: &mut conflict,
    };
    let result = check.deserialize(&mut serde_json::Deserializer::from_slice(bytes));
    if let Some(error) = conflict {
        return Err(error);
    }
    // 主记录可以是截断的 JSON，但命名记录中类型错误的身份字段不能视作缺失。
    if let Err(e) = result
        && e.is_data()
        && id != ProjectId::Default
    {
        return Err(e.into());
    }
    Ok(())
}
