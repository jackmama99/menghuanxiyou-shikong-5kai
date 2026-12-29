//! Reader D 模式返回的 OCR 画面模型。

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Word {
    #[serde(default, rename = "X", alias = "x")]
    pub x: i32,
    #[serde(default, rename = "Y", alias = "y")]
    pub y: i32,
    #[serde(default, rename = "P", alias = "p")]
    pub p: i32,
    #[serde(default, rename = "T", alias = "t")]
    pub t: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Screen {
    #[serde(default, rename = "Tag")]
    pub tag: String,
    #[serde(default, rename = "MgHint")]
    pub mg_hint: String,
    #[serde(default, rename = "MgHud")]
    pub mg_hud: bool,
    #[serde(default, rename = "MgConflict")]
    pub mg_conflict: bool,
    #[serde(default, rename = "RewardBar")]
    pub reward_bar: i32,
    #[serde(default, rename = "RewardValue")]
    pub reward_value: i32,
    #[serde(default, rename = "HudLevel")]
    pub hud_level: i32,
    #[serde(default, rename = "BagTab")]
    pub bag_tab: i32,
    #[serde(default, rename = "DigLayout")]
    pub dig_layout: i32,
    #[serde(default, rename = "DigQuick")]
    pub dig_quick: i32,
    #[serde(default, rename = "DigStamp")]
    pub dig_stamp: String,
    #[serde(default, rename = "Words")]
    pub words: Vec<Word>,
    #[serde(default, rename = "Cells")]
    pub cells: Vec<Vec<i32>>,
}

impl Screen {
    pub fn parse(json: &str) -> Result<Self, serde_json::Error> {
        let mut screen: Self = serde_json::from_str(json.trim_start_matches('\u{feff}'))?;
        screen
            .words
            .retain(|word| !word.t.is_empty() || word.p != 0 || word.x != 0 || word.y != 0);
        Ok(screen)
    }

    pub fn find(
        &self,
        text: &str,
        x: Option<i32>,
        y: Option<i32>,
        dx: i32,
        dy: i32,
        min_p: i32,
    ) -> Option<&Word> {
        if text.trim().is_empty() {
            return None;
        }
        // Negative tolerances are never meaningful. Normalising here keeps a
        // caller supplied value from turning a broad search into an accidental
        // no-op, while the i64 subtraction below avoids i32 overflow on bad OCR
        // coordinates.
        let dx = i64::from(dx.max(0));
        let dy = i64::from(dy.max(0));
        self.words
            .iter()
            .filter(|word| word.t.trim() == text.trim() && word.p >= min_p)
            .filter(|word| {
                x.is_none_or(|expected| (i64::from(word.x) - i64::from(expected)).abs() <= dx)
            })
            .filter(|word| {
                y.is_none_or(|expected| (i64::from(word.y) - i64::from(expected)).abs() <= dy)
            })
            .max_by_key(|word| word.p)
    }

    pub fn find_like(&self, part: &str, min_p: i32) -> Option<&Word> {
        if part.trim().is_empty() {
            return None;
        }
        self.words
            .iter()
            .filter(|word| word.t.contains(part) && word.p >= min_p)
            .max_by_key(|word| word.p)
    }

    pub fn has(&self, text: &str) -> bool {
        self.find(text, None, None, 14, 12, 880).is_some() || self.find_like(text, 880).is_some()
    }

    /// 只使用坐标和文字，不使用 OCR 置信度，避免同一画面的 P 轻微抖动导致误判。
    pub fn fingerprint(&self) -> String {
        let mut words: Vec<&Word> = self
            .words
            .iter()
            .filter(|word| !word.t.is_empty())
            .collect();
        words.sort_by(|a, b| {
            (a.x, a.y, &a.t)
                .cmp(&(b.x, b.y, &b.t))
                .then(Ordering::Equal)
        });
        let body = words
            .into_iter()
            .map(|word| format!("{},{},{}", word.x, word.y, word.t))
            .collect::<Vec<_>>()
            .join(";");
        format!("{}|{}", self.tag, body)
    }

    pub fn brief(&self, max_words: usize) -> String {
        let names = self
            .words
            .iter()
            .filter(|word| !word.t.is_empty())
            .take(max_words)
            .map(|word| word.t.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        format!("Tag={} 词={} {}", self.tag, self.words.len(), names)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Screen {
        Screen::parse(r#"{"Tag":"LIST","Words":[{"X":280,"Y":51,"P":970,"T":"活动"},{"X":470,"Y":140,"P":960,"T":"日常活动"}],"Cells":[[494,244,1]]}"#).unwrap()
    }

    #[test]
    fn parses_and_finds_words() {
        let screen = sample();
        assert_eq!(screen.tag, "LIST");
        assert_eq!(screen.words.len(), 2);
        assert_eq!(
            screen
                .find("活动", Some(280), Some(51), 14, 12, 880)
                .unwrap()
                .p,
            970
        );
        assert!(screen
            .find("活动", Some(600), Some(300), 14, 12, 880)
            .is_none());
        assert!(screen.has("日常活动"));
        assert_eq!(screen.cells[0][2], 1);
    }

    #[test]
    fn fingerprint_ignores_confidence() {
        let a = sample();
        let mut b = sample();
        b.words[0].p = 900;
        assert_eq!(a.fingerprint(), b.fingerprint());
        b.words[1].t = "日常活".into();
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn rejects_empty_queries_and_handles_extreme_coordinates() {
        let screen = Screen {
            words: vec![Word {
                x: i32::MIN,
                y: i32::MAX,
                p: 999,
                t: "极端".into(),
            }],
            ..Default::default()
        };
        assert!(screen.find("", None, None, 10, 10, 0).is_none());
        assert!(screen.find_like("", 0).is_none());
        assert!(screen
            .find(
                "极端",
                Some(i32::MAX),
                Some(i32::MIN),
                i32::MAX,
                i32::MAX,
                0
            )
            .is_none());
    }
}
