//! Where each piece is on aquarium/things.webp; written by scenes/blender/tank.py.

#[derive(Clone, Copy)]
pub struct Piece {
    /// left, top, right, bottom
    pub uv: [f32; 4],
    /// width over height
    pub aspect: f32,
}

pub const ALMOND_1: Piece = Piece { uv: [0.18384, 0.64648, 0.24146, 0.85938], aspect: 0.5413 };
pub const ALMOND_2: Piece = Piece { uv: [0.24536, 0.64648, 0.30151, 0.85791], aspect: 0.5312 };
pub const BAMBOO_1: Piece = Piece { uv: [0.00195, 0.00391, 0.03247, 0.63867], aspect: 0.0962 };
pub const BAMBOO_2: Piece = Piece { uv: [0.03638, 0.00391, 0.06567, 0.63867], aspect: 0.0923 };
pub const BAMBOO_3: Piece = Piece { uv: [0.06958, 0.00391, 0.09790, 0.63867], aspect: 0.0892 };
pub const BAMBOO_4: Piece = Piece { uv: [0.10181, 0.00391, 0.13159, 0.63867], aspect: 0.0938 };
pub const BAMBOO_5: Piece = Piece { uv: [0.13550, 0.00391, 0.16650, 0.63867], aspect: 0.0977 };
pub const BAMBOO_6: Piece = Piece { uv: [0.17041, 0.00391, 0.20361, 0.63867], aspect: 0.1046 };
pub const BUSH_1: Piece = Piece { uv: [0.37598, 0.64648, 0.44482, 0.77490], aspect: 1.0722 };
pub const BUSH_2: Piece = Piece { uv: [0.52905, 0.64648, 0.60425, 0.76807], aspect: 1.2369 };
pub const BUSH_3: Piece = Piece { uv: [0.30542, 0.64648, 0.37207, 0.77783], aspect: 1.0149 };
pub const BUSH_4: Piece = Piece { uv: [0.44873, 0.64648, 0.52515, 0.76953], aspect: 1.2421 };
pub const CABLE: Piece = Piece { uv: [0.20752, 0.00391, 0.22119, 0.54102], aspect: 0.0509 };
pub const FALLEN_1: Piece = Piece { uv: [0.60815, 0.64648, 0.70215, 0.69971], aspect: 3.5321 };
pub const FALLEN_2: Piece = Piece { uv: [0.70605, 0.64648, 0.79346, 0.69580], aspect: 3.5446 };
pub const FILTER: Piece = Piece { uv: [0.10303, 0.64648, 0.15308, 0.87158], aspect: 0.4447 };
pub const HEATER: Piece = Piece { uv: [0.00195, 0.64648, 0.03198, 0.93555], aspect: 0.2078 };
pub const HORNWORT_1: Piece = Piece { uv: [0.78906, 0.00391, 0.86182, 0.37061], aspect: 0.3968 };
pub const HORNWORT_2: Piece = Piece { uv: [0.63184, 0.00391, 0.70654, 0.37158], aspect: 0.4064 };
pub const HORNWORT_3: Piece = Piece { uv: [0.55371, 0.00391, 0.62793, 0.37256], aspect: 0.4026 };
pub const HORNWORT_4: Piece = Piece { uv: [0.71045, 0.00391, 0.78516, 0.37158], aspect: 0.4064 };
pub const LANTERN: Piece = Piece { uv: [0.22510, 0.00391, 0.34619, 0.44580], aspect: 0.5481 };
pub const LEAF_1: Piece = Piece { uv: [0.07080, 0.64648, 0.09912, 0.87744], aspect: 0.2452 };
pub const LEAF_2: Piece = Piece { uv: [0.35010, 0.00391, 0.38330, 0.42725], aspect: 0.1569 };
pub const LEAF_3: Piece = Piece { uv: [0.38721, 0.00391, 0.44580, 0.41797], aspect: 0.2830 };
pub const LEAF_4: Piece = Piece { uv: [0.92920, 0.00391, 0.98877, 0.35205], aspect: 0.3422 };
pub const LEAF_5: Piece = Piece { uv: [0.86572, 0.00391, 0.92529, 0.36230], aspect: 0.3324 };
pub const LEAF_6: Piece = Piece { uv: [0.44971, 0.00391, 0.50879, 0.41797], aspect: 0.2854 };
pub const LEAF_7: Piece = Piece { uv: [0.51270, 0.00391, 0.54980, 0.39941], aspect: 0.1877 };
pub const LEAF_8: Piece = Piece { uv: [0.03589, 0.64648, 0.06689, 0.90771], aspect: 0.2374 };
pub const THERMOMETER: Piece = Piece { uv: [0.15698, 0.64648, 0.17993, 0.87109], aspect: 0.2043 };
