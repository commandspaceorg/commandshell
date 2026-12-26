use serde::{Deserialize, Deserializer, Serialize, Serializer, de};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program(pub PathBuf, pub Vec<String>);

impl Serialize for Program {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if self.1.is_empty() {
            self.0.serialize(serializer)
        } else {
            let mut v = Vec::with_capacity(self.1.len() + 1);
            v.push(self.0.to_string_lossy().into_owned());
            v.extend(self.1.clone());
            v.serialize(serializer)
        }
    }
}

impl<'de> Deserialize<'de> for Program {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct ProgramVisitor;

        impl<'de> de::Visitor<'de> for ProgramVisitor {
            type Value = Program;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string or a nonempty sequence of strings")
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(Program(PathBuf::from(v), Vec::new()))
            }

            fn visit_string<E>(self, v: String) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(Program(PathBuf::from(v), Vec::new()))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: de::SeqAccess<'de>,
            {
                let first: String = seq
                    .next_element()?
                    .ok_or_else(|| de::Error::custom("program array cannot be empty"))?;

                let mut args = Vec::new();
                while let Some(arg) = seq.next_element()? {
                    args.push(arg);
                }

                Ok(Program(PathBuf::from(first), args))
            }
        }

        deserializer.deserialize_any(ProgramVisitor)
    }
}
