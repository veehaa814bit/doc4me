//! The command line through its binary.
mod convert_fields;
mod convert_font_notices;
mod convert_password;
mod convert_region;
mod craft_zip;
mod custom_dictionary;
mod documents;
mod inspect_language;
#[cfg(all(unix, not(target_os = "macos")))]
mod non_utf8_args;
mod password_env;
mod picture_then_typing;
mod reproducible_pdf;
mod strict;
mod styles;
mod text_stories;
mod text_tracked;
mod validate;
mod wrote_on_stdout;
