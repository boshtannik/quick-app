//! Marker types used by the Rust component definition structs in
//! [`components`](crate::components). They exist so the component schema is
//! real, compile-checked Rust with doc comments.

pub struct Identifier;
pub struct Text;
pub struct Bool;
pub struct Float;
pub struct PositiveInt;
pub struct Index;
pub struct IndexList;
pub struct Options;
pub struct MenuName;
pub struct InputStyle;
pub struct TimeOfDay;
pub struct DateIso;
pub struct ColorHex;
pub struct UnitText;
pub struct DigitText;

/// Marker trait for components whose focused value adjustment accelerates on
/// rapid repeated changes and returns to calm 1x precision after a short pause.
pub trait AcceleratedAdjustment {}

/// Default next field for a right/good gesture. Moving right wraps from the
/// last field back to the first.
pub fn next_picker_field(active: i32, field_count: i32) -> i32 {
    let field_count = field_count.max(1);
    let active = active.clamp(0, field_count - 1);
    if active + 1 >= field_count {
        0
    } else {
        active + 1
    }
}

/// Marker and default-behaviour trait for multi-field picker components.
///
/// Implementors only declare how many fields they have; the default method
/// provides shared right/good field navigation. Left/bad always cancels and
/// closes the picker without requiring a walk back to the first field.
pub trait FieldNavigation {
    /// Number of independently adjustable fields in the component.
    const FIELD_COUNT: i32;

    /// Field selected by a right/good gesture.
    fn next_field(active: i32) -> i32 {
        next_picker_field(active, Self::FIELD_COUNT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ThreeFieldPicker;

    impl FieldNavigation for ThreeFieldPicker {
        const FIELD_COUNT: i32 = 3;
    }

    #[test]
    fn default_field_navigation_wraps_right() {
        assert_eq!(ThreeFieldPicker::next_field(0), 1);
        assert_eq!(ThreeFieldPicker::next_field(1), 2);
        assert_eq!(ThreeFieldPicker::next_field(2), 0);
    }
}
