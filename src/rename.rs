//! 工程导出和旧版复制重命名共用的编号规则。
pub mod idx_name {
    // 保留旧版的公开路径，编号生成器本身不依赖界面状态。
    #[cfg(feature = "legacy")]
    pub use crate::legacy::input_panel::RenamePatternState;

    /// 按 aNbM 规则生成层内编号，例如 a1b2 从 a00 到 z99。
    #[derive(Debug, PartialEq, Eq, Clone)]
    pub struct IndexName {
        /// 字母位数、数字上限、数字位数。
        pub style: (u32, u32, u32),
        pub max_size: u32,
        pub now_num: u32,
        pub current_index: (Vec<char>, u32),
    }

    impl IndexName {
        pub fn new(style: &str) -> Option<Self> {
            // u32 还允许前导加号，命名规则只接受十进制数字。
            fn width(s: &str) -> Option<u32> {
                if !s.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                s.parse().ok()
            }
            let (letters, digits) = style.strip_prefix('a')?.split_once('b')?;
            let letters = width(letters)?;
            let digits = width(digits)?;
            if letters == 0 && digits == 0 {
                return None;
            }
            // 在分配字符数组前检查每一层的编号容量。
            let numbers = 10u32.checked_pow(digits)?;
            let max_size = 26u32.checked_pow(letters)?.checked_mul(numbers)?;
            Some(Self {
                style: (letters, numbers - 1, digits),
                max_size,
                now_num: 0,
                current_index: (vec!['a'; letters as usize], 0),
            })
        }
    }

    impl Iterator for IndexName {
        type Item = String;

        fn next(&mut self) -> Option<String> {
            use std::fmt::Write;
            if self.now_num >= self.max_size {
                return None;
            }
            let (_, limit, digits) = self.style;
            let (letters, number) = &mut self.current_index;
            let mut name: String = letters.iter().collect();
            if digits > 0 {
                write!(name, "{number:0width$}", width = digits as usize).unwrap();
            }
            if *number == limit {
                *number = 0;
                for ch in letters.iter_mut().rev() {
                    if *ch != 'z' {
                        *ch = char::from(*ch as u8 + 1);
                        break;
                    }
                    *ch = 'a';
                }
            } else {
                *number += 1;
            }
            self.now_num += 1;
            Some(name)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::idx_name::IndexName;

    #[test]
    fn rejects_malformed_empty_and_overflowing_patterns() {
        for pattern in [
            "",
            "a2",
            "ab",
            "a0b0",
            "a1b",
            "ab1",
            "a+1b2",
            "a1b+2",
            "a1b1b2",
            "A1B2",
            "a1b2 ",
            "a1b2\n",
            "a１b２",
            "a0b10",
            "a7b0",
            "a1b9",
            "a4294967296b1",
        ] {
            assert_eq!(IndexName::new(pattern), None, "{pattern:?}");
        }
    }

    #[test]
    fn numbering_stops_at_capacity() {
        for (pattern, style, first, last, capacity) in [
            ("a0b1", (0, 9, 1), "0", "9", 10),
            ("a1b0", (1, 0, 0), "a", "z", 26),
            ("a1b2", (1, 99, 2), "a00", "z99", 2600),
            ("a2b1", (2, 9, 1), "aa0", "zz9", 6760),
        ] {
            let mut names = IndexName::new(pattern).unwrap();
            assert_eq!(names.style, style);
            assert_eq!(names.max_size, capacity);
            assert_eq!(names.now_num, 0);
            assert_eq!(names.current_index, (vec!['a'; style.0 as usize], 0));
            assert_eq!(names.next().as_deref(), Some(first));
            assert_eq!(names.nth(capacity as usize - 2).as_deref(), Some(last));
            assert_eq!(names.now_num, capacity);
            assert_eq!(names.next(), None);
        }
    }

    #[test]
    fn numbering_carries_from_digits_through_letters() {
        let mut names = IndexName::new("a02b01").unwrap();
        assert_eq!(names.nth(258).as_deref(), Some("az8"));
        assert_eq!(names.next().as_deref(), Some("az9"));
        assert_eq!(names.next().as_deref(), Some("ba0"));
        assert_eq!(names.next().as_deref(), Some("ba1"));
    }
}
