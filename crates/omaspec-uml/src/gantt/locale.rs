//! Localized weekday and month names for Gantt chart calendar headers
//! (`language en|de|fr|es|ja|zh|ko`).

/// Supported calendar languages for Gantt headers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    En,
    De,
    Fr,
    Es,
    Ja,
    Zh,
    Ko,
}

impl Language {
    pub fn parse(code: &str) -> Option<Language> {
        match code.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Language::En),
            "de" => Some(Language::De),
            "fr" => Some(Language::Fr),
            "es" => Some(Language::Es),
            "ja" | "jp" => Some(Language::Ja),
            "zh" | "cn" | "zh-cn" | "zh_cn" => Some(Language::Zh),
            "ko" | "kr" => Some(Language::Ko),
            _ => None,
        }
    }

    /// Short weekday label for ISO weekday `iso` (1 = Monday .. 7 = Sunday).
    pub fn weekday_short(self, iso: u8) -> &'static str {
        let idx = usize::from(iso.clamp(1, 7) - 1);
        match self {
            Language::En => ["M", "T", "W", "T", "F", "S", "S"][idx],
            Language::De => ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"][idx],
            Language::Fr => ["Lu", "Ma", "Me", "Je", "Ve", "Sa", "Di"][idx],
            Language::Es => ["Lu", "Ma", "Mi", "Ju", "Vi", "Sá", "Do"][idx],
            Language::Ja => ["月", "火", "水", "木", "金", "土", "日"][idx],
            Language::Zh => ["一", "二", "三", "四", "五", "六", "日"][idx],
            Language::Ko => ["월", "화", "수", "목", "금", "토", "일"][idx],
        }
    }

    /// Abbreviated month name (`1..=12`), for coarse monthly/weekly scales.
    pub fn month_short(self, month: u32) -> &'static str {
        let idx = (month.clamp(1, 12) - 1) as usize;
        match self {
            Language::En => [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ][idx],
            Language::De => [
                "Jan", "Feb", "Mär", "Apr", "Mai", "Jun", "Jul", "Aug", "Sep", "Okt", "Nov", "Dez",
            ][idx],
            Language::Fr => [
                "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.",
                "nov.", "déc.",
            ][idx],
            Language::Es => [
                "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sep", "oct", "nov", "dic",
            ][idx],
            Language::Ja | Language::Zh => [
                "1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月",
                "12月",
            ][idx],
            Language::Ko => [
                "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월",
                "12월",
            ][idx],
        }
    }

    /// Full month name (`1..=12`).
    pub fn month_full(self, month: u32) -> &'static str {
        let idx = (month.clamp(1, 12) - 1) as usize;
        match self {
            Language::En => [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ][idx],
            Language::De => [
                "Januar",
                "Februar",
                "März",
                "April",
                "Mai",
                "Juni",
                "Juli",
                "August",
                "September",
                "Oktober",
                "November",
                "Dezember",
            ][idx],
            Language::Fr => [
                "janvier",
                "février",
                "mars",
                "avril",
                "mai",
                "juin",
                "juillet",
                "août",
                "septembre",
                "octobre",
                "novembre",
                "décembre",
            ][idx],
            Language::Es => [
                "enero",
                "febrero",
                "marzo",
                "abril",
                "mayo",
                "junio",
                "julio",
                "agosto",
                "septiembre",
                "octubre",
                "noviembre",
                "diciembre",
            ][idx],
            Language::Ja | Language::Zh => self.month_short(month),
            Language::Ko => self.month_short(month),
        }
    }

    /// Month and year banner (`July 2020`, `Juli 2020`, `2020年7月`, `2020년 7월`).
    pub fn month_year(self, year: i32, month: u32) -> String {
        match self {
            Language::Ja | Language::Zh => format!("{year}年{month}月"),
            Language::Ko => format!("{year}년 {month}월"),
            _ => format!("{} {year}", self.month_full(month)),
        }
    }

    /// Short month and year banner for weekly groups.
    pub fn month_year_short(self, year: i32, month: u32) -> String {
        match self {
            Language::Ja | Language::Zh => format!("{year}年{month}月"),
            Language::Ko => format!("{year}년 {month}월"),
            _ => format!("{} {year}", self.month_short(month)),
        }
    }
}
