//! 위젯을 놓을 자리를 정한다.
//!
//! 여러 모니터에 걸친 좌표의 단위는 OS마다 다르다. Windows는 물리 픽셀이고 macOS는 논리 픽셀이다.
//! 여기서는 그 단위를 "화면 좌표"라고 부르고, 모니터마다 논리 픽셀로 바꾸는 배율을 함께 받는다.

use serde::{Deserialize, Serialize};

const MARGIN: f64 = 24.0;
/// 트레이 아이콘과 그 옆에 잠깐 띄우는 위젯의 간격.
const GAP: f64 = 6.0;
/// 이만큼은 화면 안에 보여야 사용자가 다시 끌어올 수 있다.
const MIN_VISIBLE: f64 = 48.0;

/// 크기를 함께 저장하지 않던 버전에서 쓰던 가장 넓은 너비.
const OLD_WIDTH: f64 = 320.0;

/// 사용자가 위젯을 놓은 자리. 모니터의 왼쪽 위를 기준으로 한 논리 픽셀이라 모니터 배치나 배율이 바뀌어도 같은 자리를 가리킨다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Position {
    pub monitor: Option<String>,
    pub x: f64,
    pub y: f64,
    /// 그때의 창 크기. 크기가 달라졌을 때 어느 쪽 가장자리를 지킬지 정하는 데 쓴다.
    #[serde(default)]
    pub size: Option<WindowSize>,
}

/// 모니터에서 창을 놓을 수 있는 영역. 위치와 크기는 화면 좌표다.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub name: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// 논리 픽셀 하나에 해당하는 화면 좌표의 크기.
    pub scale: f64,
    pub primary: bool,
}

/// 창이나 아이콘이 차지하는 영역. 화면 좌표다.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Area {
    #[must_use]
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// 창의 논리 픽셀 크기.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f64,
    pub height: f64,
}

impl Screen {
    fn contains(&self, x: f64, y: f64) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    fn at(&self, x: f64, y: f64) -> (f64, f64) {
        (self.x + x * self.scale, self.y + y * self.scale)
    }
}

/// 놓은 뒤에 너비가 달라졌으면 가까운 쪽 가장자리를 지키고, 화면 안에 들어오게 한다.
/// 저장된 자리에서만 계산하므로 원래 크기로 돌아가면 원래 자리로 돌아간다.
fn anchored(saved: &Position, size: WindowSize, (width, height): (f64, f64)) -> (f64, f64) {
    let was = saved.size.unwrap_or(WindowSize {
        width: size.width.min(OLD_WIDTH),
        height: size.height,
    });
    let mut x = saved.x;
    if was.width != size.width {
        if width - (saved.x + was.width) < saved.x {
            x += was.width - size.width;
        }
        x = x.min(width - size.width).max(0.0);
    }
    // 사용자가 일부러 화면 아래로 걸쳐 놓았으면 그대로 둔다.
    let y = if saved.y + was.height <= height {
        saved.y.min(height - size.height)
    } else {
        saved.y
    };
    (x, y)
}

/// 창을 놓을 화면 좌표. 저장된 모니터가 있으면 그 자리로, 없으면 주 모니터의 오른쪽 위로 정한다.
pub fn place(saved: Option<&Position>, screens: &[Screen], size: WindowSize) -> Option<(f64, f64)> {
    let known = saved.and_then(|saved| {
        let screen = screens.iter().find(|screen| screen.name == saved.monitor)?;
        Some((screen, saved))
    });
    if let Some((screen, saved)) = known {
        let room = (screen.width / screen.scale, screen.height / screen.scale);
        let (x, y) = anchored(saved, size, room);
        // 제목 막대가 없는 창이라 위쪽이 화면 밖으로 나가면 잡을 곳이 없다.
        return Some(screen.at(
            x.min(room.0 - MIN_VISIBLE).max(MIN_VISIBLE - size.width),
            y.min(room.1 - MIN_VISIBLE).max(0.0),
        ));
    }
    let screen = screens.iter().find(|s| s.primary).or(screens.first())?;
    let left = screen.width / screen.scale - size.width - MARGIN;
    Some(screen.at(left.max(0.0), MARGIN))
}

/// 트레이(Windows)나 메뉴 막대(macOS)의 아이콘 옆에 놓을 화면 좌표.
/// 아이콘은 작업 영역 밖에 있으므로 가장 가까운 모니터를 고르고, 아이콘이 위에 있으면 아래로, 아래에 있으면 위로 펼친다.
pub fn beside(icon: Area, screens: &[Screen], size: WindowSize) -> Option<(f64, f64)> {
    let (x, y) = (icon.x + icon.width / 2.0, icon.y + icon.height / 2.0);
    let distance = |screen: &Screen| {
        let dx = x - x.clamp(screen.x, screen.x + screen.width);
        let dy = y - y.clamp(screen.y, screen.y + screen.height);
        dx.hypot(dy)
    };
    let screen = screens
        .iter()
        .min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    let (width, height) = (size.width * screen.scale, size.height * screen.scale);
    let gap = GAP * screen.scale;
    let bottom = screen.y + screen.height;
    let left = (x - width / 2.0).min(screen.x + screen.width - width - gap);
    let top = if y < screen.y + screen.height / 2.0 {
        (icon.y + icon.height).max(screen.y) + gap
    } else {
        icon.y.min(bottom) - height - gap
    };
    Some((
        left.max(screen.x + gap),
        top.min(bottom - height - gap).max(screen.y),
    ))
}

/// 화면 좌표를 저장할 형태로 바꾼다. 창의 가운데가 있는 모니터를 기준으로 삼는다.
pub fn describe((x, y): (f64, f64), screens: &[Screen], size: WindowSize) -> Option<Position> {
    let screen = screens.iter().find(|screen| {
        screen.contains(
            x + size.width * screen.scale / 2.0,
            y + size.height * screen.scale / 2.0,
        )
    })?;
    Some(Position {
        monitor: screen.name.clone(),
        x: (x - screen.x) / screen.scale,
        y: (y - screen.y) / screen.scale,
        size: Some(size),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: WindowSize = WindowSize {
        width: 320.0,
        height: 200.0,
    };

    fn screen(name: &str, x: f64, scale: f64) -> Screen {
        Screen {
            name: Some(name.into()),
            x,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
            scale,
            primary: name == "A",
        }
    }

    fn at(monitor: &str, x: f64, y: f64) -> Position {
        Position {
            monitor: Some(monitor.into()),
            x,
            y,
            size: Some(SIZE),
        }
    }

    #[test]
    fn returns_to_the_same_spot_even_if_the_monitor_moved() {
        let before = [screen("A", 0.0, 1.0), screen("B", 1920.0, 1.0)];
        let saved = describe((2000.0, 100.0), &before, SIZE);
        let after = [screen("A", 0.0, 1.0), screen("B", -1920.0, 1.0)];
        assert_eq!(place(saved.as_ref(), &after, SIZE), Some((-1840.0, 100.0)));
    }

    #[test]
    fn mixed_scales_round_trip() {
        let screens = [screen("A", 0.0, 1.0), screen("B", 1920.0, 1.5)];
        let saved = describe((2070.0, 150.0), &screens, SIZE).unwrap();
        assert_eq!(saved, at("B", 100.0, 100.0));
        assert_eq!(place(Some(&saved), &screens, SIZE), Some((2070.0, 150.0)));
    }

    #[test]
    fn positions_past_the_edge_are_pulled_back_just_enough() {
        let screens = [screen("A", 0.0, 1.0)];
        for (saved, expected) in [
            (at("A", 1900.0, 10.0), (1872.0, 10.0)),
            (at("A", -300.0, 10.0), (-272.0, 10.0)),
            (at("A", 10.0, -5.0), (10.0, 0.0)),
            (at("A", 10.0, 1070.0), (10.0, 1032.0)),
            (at("A", -20.0, 10.0), (-20.0, 10.0)),
        ] {
            assert_eq!(
                place(Some(&saved), &screens, SIZE),
                Some(expected),
                "{saved:?}"
            );
        }
    }

    #[test]
    fn a_wider_window_keeps_the_nearer_edge_and_comes_back() {
        let screens = [screen("A", 0.0, 1.0)];
        let wide = |width| WindowSize { width, ..SIZE };
        for (saved, width, expected) in [
            (at("A", 1576.0, 24.0), 962.0, 934.0), // 오른쪽에 두었으면 왼쪽으로 펼친다
            (at("A", 100.0, 24.0), 962.0, 100.0),
            (at("A", 900.0, 24.0), 1283.0, 0.0), // 오른쪽 끝을 지키면 왼쪽으로 넘친다
            (at("A", 700.0, 24.0), 1283.0, 637.0), // 왼쪽 끝을 지키면 오른쪽으로 넘친다
            (at("A", 1576.0, 24.0), 240.0, 1656.0),
        ] {
            let place = |size| place(Some(&saved), &screens, size);
            assert_eq!(place(wide(width)), Some((expected, 24.0)), "{saved:?}");
            assert_eq!(place(SIZE), Some((saved.x, 24.0)), "{saved:?}");
        }
        // 크기를 저장하지 않던 버전의 설정
        let old = Position {
            size: None,
            ..at("A", 1576.0, 24.0)
        };
        assert_eq!(place(Some(&old), &screens, SIZE), Some((1576.0, 24.0)));
        assert_eq!(
            place(Some(&old), &screens, wide(962.0)),
            Some((934.0, 24.0))
        );
    }

    #[test]
    fn a_taller_window_stays_on_the_screen_unless_it_was_hanging_off() {
        let screens = [screen("A", 0.0, 1.0)];
        let tall = WindowSize {
            height: 500.0,
            ..SIZE
        };
        for (y, expected) in [(100.0, 100.0), (880.0, 580.0), (900.0, 900.0)] {
            assert_eq!(
                place(Some(&at("A", 10.0, y)), &screens, tall),
                Some((10.0, expected))
            );
        }
    }

    #[test]
    fn opens_next_to_the_tray_icon_without_leaving_the_screen() {
        // 작업 표시줄이 아래에 있는 Windows와 메뉴 막대가 위에 있는 macOS
        let windows = |scale| Screen {
            height: 1080.0 - 48.0 * scale,
            ..screen("A", 0.0, scale)
        };
        let mac = Screen {
            y: 25.0,
            height: 1055.0,
            ..screen("A", 0.0, 1.0)
        };
        let icon = |x, y, side| Area {
            x,
            y,
            width: side,
            height: side,
        };
        let tall = WindowSize {
            height: 2000.0,
            ..SIZE
        };
        for (icon, screen, size, expected) in [
            (
                icon(1000.0, 1044.0, 24.0),
                windows(1.0),
                SIZE,
                (852.0, 826.0),
            ),
            (
                icon(1800.0, 1044.0, 24.0),
                windows(1.0),
                SIZE,
                (1594.0, 826.0),
            ),
            (
                icon(1700.0, 1026.0, 36.0),
                windows(1.5),
                SIZE,
                (1431.0, 699.0),
            ),
            (
                icon(1500.0, 900.0, 24.0),
                windows(1.0),
                SIZE,
                (1352.0, 694.0),
            ), // 숨은 아이콘 목록
            (icon(1000.0, 0.0, 24.0), mac.clone(), SIZE, (852.0, 31.0)),
            (icon(1000.0, 0.0, 24.0), mac, tall, (852.0, 25.0)),
        ] {
            assert_eq!(beside(icon, &[screen], size), Some(expected), "{icon:?}");
        }
        let second = [windows(1.0), screen("B", 1920.0, 1.0)];
        let placed = beside(icon(3000.0, 1081.0, 24.0), &second, SIZE);
        assert_eq!(placed, Some((2852.0, 874.0)));
        assert_eq!(beside(icon(0.0, 0.0, 24.0), &[], SIZE), None);
    }

    #[test]
    fn missing_monitor_falls_back_to_the_primary_corner() {
        let screens = [screen("B", 1920.0, 1.0), screen("A", 0.0, 1.5)];
        let corner = Some((1920.0 - (320.0 + 24.0) * 1.5, 24.0 * 1.5));
        assert_eq!(place(Some(&at("gone", 5.0, 5.0)), &screens, SIZE), corner);
        assert_eq!(place(None, &screens, SIZE), corner);
        assert_eq!(place(None, &[], SIZE), None);
    }
}
