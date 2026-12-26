//! 장면: 시간에 따라 움직이고 캔버스에 자신을 그린다.

pub mod aquarium;
pub mod fire;
pub mod pet;

use crate::canvas::Canvas;
use crate::status::Summary;

pub trait Scene {
    /// 화면 크기와, 맨 아래 `floor` 줄(상태 패널이 얹힐 바닥)을 알려준다.
    /// 장면은 바닥 줄도 자기 방식대로 채운다 (벽난로라면 숯불층).
    fn resize(&mut self, w: usize, h: usize, floor: usize);
    fn step(&mut self, dt: f32);
    fn render(&mut self, c: &mut Canvas);
    /// 상태 패널이 없을 때의 기본 바닥 줄 수.
    fn base_floor(&self, h: usize) -> usize;
    /// herdr 상태 요약. 반응하는 장면만 쓴다 (작업이 많으면 불이 세지는 식).
    fn set_status(&mut self, _s: &Summary) {}
}

pub fn by_name(name: &str) -> Option<Box<dyn Scene>> {
    match name {
        "fire" | "fireplace" => Some(Box::new(fire::Fire::new())),
        "aquarium" | "fish" => Some(Box::new(aquarium::Aquarium::new())),
        "pet" | "dog" => Some(Box::new(pet::Pet::new())),
        _ => None,
    }
}

pub const NAMES: &[&str] = &["fire", "aquarium", "pet"];
