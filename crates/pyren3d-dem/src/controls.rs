//! Flight keys are physical positions (`KeyboardEvent.code`), so an AZERTY
//! keyboard moves with ZQSD without a layout setting. `KeyW` is forward even
//! when that key prints "z".

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlyAxis {
    Forward,
    Back,
    Left,
    Right,
    Up,
    Down,
}

pub fn fly_axis(code: &str) -> Option<FlyAxis> {
    match code {
        "KeyW" | "ArrowUp" => Some(FlyAxis::Forward),
        "KeyS" | "ArrowDown" => Some(FlyAxis::Back),
        "KeyA" | "ArrowLeft" => Some(FlyAxis::Left),
        "KeyD" | "ArrowRight" => Some(FlyAxis::Right),
        "KeyE" | "Space" => Some(FlyAxis::Up),
        "KeyQ" | "KeyC" => Some(FlyAxis::Down),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_w_is_forward_not_the_azerty_letter() {
        assert_eq!(fly_axis("KeyW"), Some(FlyAxis::Forward));
        assert_eq!(fly_axis("KeyZ"), None);
        assert_eq!(fly_axis("KeyA"), Some(FlyAxis::Left));
        assert_eq!(fly_axis("KeyQ"), Some(FlyAxis::Down));
        assert_eq!(fly_axis("Space"), Some(FlyAxis::Up));
        assert_eq!(fly_axis("KeyE"), Some(FlyAxis::Up));
        assert_eq!(fly_axis("KeyC"), Some(FlyAxis::Down));
    }
}
