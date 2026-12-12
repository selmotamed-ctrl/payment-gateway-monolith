//! Authentic-looking Libyan operational data.
//!
//! Port of `core-back/prisma/syntheticSeeder/libyanDataCatalog.ts`. The catalogue is bilingual so
//! Arabic and English dashboards both render real names; the Arabic and English surname lists are
//! index-aligned (the TypeScript comment records the 15-vs-14 bug this avoids).

use crate::synthetic_seed::prng::Prng;

pub const FIRST_NAMES_AR: [&str; 20] = [
    "محمد",
    "أحمد",
    "علي",
    "يوسف",
    "عمر",
    "خالد",
    "سالم",
    "مريم",
    "فاطمة",
    "عائشة",
    "ليلى",
    "نور",
    "هدى",
    "سارة",
    "إبراهيم",
    "مصطفى",
    "عبدالله",
    "حسن",
    "زينب",
    "رقية",
];

pub const FIRST_NAMES_EN: [&str; 20] = [
    "Mohamed", "Ahmed", "Ali", "Yousef", "Omar", "Khaled", "Salem", "Mariam", "Fatima", "Aisha",
    "Layla", "Nour", "Huda", "Sara", "Ibrahim", "Mustafa", "Abdullah", "Hassan", "Zainab",
    "Ruqaya",
];

pub const LAST_NAMES_AR: [&str; 14] = [
    "المصراتي",
    "الطرابلسي",
    "البنغازي",
    "الزوي",
    "الورفلي",
    "العبيدي",
    "الشريف",
    "المبروك",
    "الفيتوري",
    "السنوسي",
    "الجحاوي",
    "الزنتاني",
    "الغرياني",
    "الدرسي",
];

pub const LAST_NAMES_EN: [&str; 14] = [
    "Al-Misrati",
    "Al-Tarabulsi",
    "Al-Benghazi",
    "Al-Zawi",
    "Al-Werfalli",
    "Al-Obeidi",
    "Al-Sharif",
    "Al-Mabrouk",
    "Al-Fitouri",
    "Al-Senussi",
    "Al-Jahawi",
    "Al-Zintani",
    "Al-Ghariani",
    "Al-Darsi",
];

/// A bilingual city.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bilingual {
    pub ar: &'static str,
    pub en: &'static str,
}

pub const CITIES: [Bilingual; 8] = [
    Bilingual {
        ar: "طرابلس",
        en: "Tripoli",
    },
    Bilingual {
        ar: "بنغازي",
        en: "Benghazi",
    },
    Bilingual {
        ar: "مصراتة",
        en: "Misrata",
    },
    Bilingual {
        ar: "الزاوية",
        en: "Zawiya",
    },
    Bilingual {
        ar: "سبها",
        en: "Sabha",
    },
    Bilingual {
        ar: "طبرق",
        en: "Tobruk",
    },
    Bilingual {
        ar: "درنة",
        en: "Derna",
    },
    Bilingual {
        ar: "الخمس",
        en: "Khoms",
    },
];

/// A Libyan bank with its IBAN routing code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bank {
    pub ar: &'static str,
    pub en: &'static str,
    pub code: &'static str,
    pub iban_code: &'static str,
}

pub const BANKS: [Bank; 6] = [
    Bank {
        ar: "مصرف الجمهورية",
        en: "Jumhouria Bank",
        code: "JUM",
        iban_code: "002",
    },
    Bank {
        ar: "مصرف الوحدة",
        en: "Wahda Bank",
        code: "WAH",
        iban_code: "005",
    },
    Bank {
        ar: "مصرف الصحاري",
        en: "Sahara Bank",
        code: "SAH",
        iban_code: "004",
    },
    Bank {
        ar: "مصرف شمال أفريقيا",
        en: "North Africa Bank",
        code: "NAB",
        iban_code: "011",
    },
    Bank {
        ar: "مصرف التجاري الوطني",
        en: "National Commercial Bank",
        code: "NCB",
        iban_code: "003",
    },
    Bank {
        ar: "مصرف اليقين",
        en: "Yaqeen Bank",
        code: "YAQ",
        iban_code: "032",
    },
];

/// Merchant categories with the ticket-size band (LYD), cohort weight and counter flag.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BusinessCategory {
    pub ar: &'static str,
    pub en: &'static str,
    pub code: &'static str,
    pub min: f64,
    pub max: f64,
    pub weight: f64,
    pub pos: bool,
}

pub const BUSINESS_CATEGORIES: [BusinessCategory; 10] = [
    BusinessCategory {
        ar: "تجارة التجزئة",
        en: "Retail",
        code: "RETAIL",
        min: 15.0,
        max: 1_200.0,
        weight: 22.0,
        pos: true,
    },
    BusinessCategory {
        ar: "المطاعم والمقاهي",
        en: "Restaurants & Cafes",
        code: "RESTAURANTS",
        min: 8.0,
        max: 300.0,
        weight: 16.0,
        pos: true,
    },
    BusinessCategory {
        ar: "الصيدليات",
        en: "Pharmacies",
        code: "PHARMACY",
        min: 10.0,
        max: 450.0,
        weight: 10.0,
        pos: true,
    },
    BusinessCategory {
        ar: "الاتصالات",
        en: "Telecommunications",
        code: "TELECOM",
        min: 5.0,
        max: 150.0,
        weight: 10.0,
        pos: false,
    },
    BusinessCategory {
        ar: "العقارات",
        en: "Real Estate",
        code: "REAL_ESTATE",
        min: 500.0,
        max: 25_000.0,
        weight: 4.0,
        pos: false,
    },
    BusinessCategory {
        ar: "النقل",
        en: "Transport",
        code: "TRANSPORT",
        min: 10.0,
        max: 650.0,
        weight: 8.0,
        pos: false,
    },
    BusinessCategory {
        ar: "التعليم",
        en: "Education",
        code: "EDUCATION",
        min: 150.0,
        max: 6_000.0,
        weight: 8.0,
        pos: false,
    },
    BusinessCategory {
        ar: "الخدمات المهنية",
        en: "Professional Services",
        code: "PROFESSIONAL_SERVICES",
        min: 100.0,
        max: 5_000.0,
        weight: 9.0,
        pos: false,
    },
    BusinessCategory {
        ar: "السياحة والسفر",
        en: "Travel & Tourism",
        code: "TRAVEL",
        min: 250.0,
        max: 9_000.0,
        weight: 7.0,
        pos: false,
    },
    BusinessCategory {
        ar: "البناء والتشييد",
        en: "Construction",
        code: "CONSTRUCTION",
        min: 400.0,
        max: 20_000.0,
        weight: 6.0,
        pos: false,
    },
];

pub const BUSINESS_SUFFIXES: [Bilingual; 8] = [
    Bilingual {
        ar: "للمواد الغذائية",
        en: "Foodstuffs",
    },
    Bilingual {
        ar: "للخدمات",
        en: "Services",
    },
    Bilingual {
        ar: "للتجارة العامة",
        en: "General Trading",
    },
    Bilingual {
        ar: "للإلكترونيات",
        en: "Electronics",
    },
    Bilingual {
        ar: "للمقاولات",
        en: "Contracting",
    },
    Bilingual {
        ar: "للصيدلة",
        en: "Pharmacy",
    },
    Bilingual {
        ar: "للاتصالات",
        en: "Telecom",
    },
    Bilingual {
        ar: "للأثاث",
        en: "Furniture",
    },
];

pub const STREETS: [&str; 5] = [
    "شارع عمر المختار",
    "شارع الجمهورية",
    "شارع 17 فبراير",
    "شارع الاستقلال",
    "طريق المطار",
];

pub const ADDRESSES_EN: [&str; 5] = [
    "Omar Al-Mukhtar St",
    "Republic St",
    "17 February St",
    "Independence St",
    "Airport Road",
];

pub const PHONE_PREFIXES: [&str; 5] = ["091", "092", "093", "094", "095"];

pub const OTP_CODES: [&str; 7] = [
    "1234", "123456", "482910", "781245", "559021", "662104", "908113",
];

pub const NATIONALITIES: [&str; 7] = ["LY", "EG", "TN", "TR", "AE", "GB", "IT"];

/// A phone number from the catalogue (always present; the prefix list is non-empty).
#[must_use]
pub fn pick_phone(rng: &mut Prng) -> String {
    let prefix = rng.pick(&PHONE_PREFIXES).copied().unwrap_or("091");
    format!("{prefix}{:07}", rng.int(1_000_000, 9_999_999))
}

/// A 25-character Libyan IBAN (`LYkk BBB SSS AAAAAAAAAAAAAAA`).
#[must_use]
pub fn pick_iban(rng: &mut Prng, bank_code: &str) -> String {
    format!(
        "LY{:02}{bank_code}{:03}{:05}{:05}{:05}",
        rng.int(10, 99),
        rng.int(1, 99),
        rng.int(0, 99_999),
        rng.int(0, 99_999),
        rng.int(0, 99_999)
    )
}

/// A tax id (`######-##-#`).
#[must_use]
pub fn pick_tax_id(rng: &mut Prng) -> String {
    format!(
        "{:06}-{:02}-{}",
        rng.int(100_000, 999_999),
        rng.int(10, 99),
        rng.int(1, 9)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_lists_are_index_aligned() {
        assert_eq!(FIRST_NAMES_AR.len(), FIRST_NAMES_EN.len());
        assert_eq!(LAST_NAMES_AR.len(), LAST_NAMES_EN.len());
        assert_eq!(CITIES.len(), 8);
    }

    #[test]
    fn phones_and_ibans_have_the_documented_shape() {
        let mut rng = Prng::new("catalog");
        let phone = pick_phone(&mut rng);
        assert_eq!(phone.len(), 10);
        let iban = pick_iban(&mut rng, "002");
        assert_eq!(iban.len(), 25);
        assert!(iban.starts_with("LY"));
        let tax = pick_tax_id(&mut rng);
        assert_eq!(tax.split('-').count(), 3);
    }
}
