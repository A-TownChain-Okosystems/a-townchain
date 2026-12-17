// Copyright (c) 2026 Michael Wroblewski / ShivaCore / A-TownChain-Okosystems. All Rights Reserved.
// Game rules and validation
pub fn is_valid_move(from: (i32, i32), to: (i32, i32), max_distance: i32) -> bool {
    if max_distance < 0 {
        return false;
    }

    // Widen before subtracting: i32 subtraction and abs can overflow for
    // coordinates near i32::MIN/i32::MAX. i64 safely contains the full
    // Manhattan distance of two i32 coordinate pairs.
    let dx = (i64::from(to.0) - i64::from(from.0)).abs();
    let dy = (i64::from(to.1) - i64::from(from.1)).abs();

    dx + dy <= i64::from(max_distance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_move() {
        assert!(is_valid_move((0, 0), (3, 3), 6));
        assert!(!is_valid_move((0, 0), (5, 5), 6));
    }

    #[test]
    fn accepts_maximum_representable_valid_axis_distance() {
        assert!(is_valid_move((i32::MIN, 0), (-1, 0), i32::MAX));
    }

    #[test]
    fn rejects_extreme_coordinates_without_overflow() {
        assert!(!is_valid_move(
            (i32::MIN, i32::MIN),
            (i32::MAX, i32::MAX),
            2
        ));
    }

    #[test]
    fn rejects_negative_distance_limit() {
        assert!(!is_valid_move((1, 1), (1, 1), -1));
    }
}
