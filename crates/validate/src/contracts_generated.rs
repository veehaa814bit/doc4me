//! Rules that say something is absent, kept apart from those that only report what was seen.
/// Rules whose failing absence conclusions cannot survive an unknown package identity.
pub(crate) const PACKAGE_ABSENCE_RULES: &[&str] = &[
    "COMMENTEX-LINK",
    "CT-MAIN-TYPE",
    "CT-UNDECLARED",
    "CUSTOMXML-SCHEMA",
    "ID-COMMENT-REF",
    "NOTE-PR-DANGLING",
    "NOTE-PR-LISTING",
    "NUM-DANGLING",
    "PKG-NO-CONTENT-TYPES",
    "PKG-NO-MAIN",
    "REF-HEADER",
    "REF-NOTE",
    "REF-STYLE",
    "REL-DANGLING",
    "REL-REF-MISSING",
    "REL-TYPED",
];
