//! Where each piece is on aquarium/things.webp; written by scenes/blender/tank.py.

#[derive(Clone, Copy)]
pub struct Piece {
    /// left, top, right, bottom
    pub uv: [f32; 4],
    /// width over height
    pub aspect: f32,
}

pub const ANUBIAS: Piece = Piece { uv: [0.50024, 0.57324, 0.58276, 0.68799], aspect: 1.4383 };
pub const BAMBOO_2: Piece = Piece { uv: [0.00195, 0.00391, 0.02783, 0.56543], aspect: 0.0922 };
pub const BAMBOO_3: Piece = Piece { uv: [0.03174, 0.00391, 0.05688, 0.56543], aspect: 0.0896 };
pub const BAMBOO_4: Piece = Piece { uv: [0.06079, 0.00391, 0.08716, 0.56543], aspect: 0.0939 };
pub const CRYPT: Piece = Piece { uv: [0.30518, 0.57324, 0.39478, 0.70215], aspect: 1.3902 };
pub const FALLEN_1: Piece = Piece { uv: [0.00195, 0.86816, 0.08154, 0.91309], aspect: 3.5435 };
pub const FALLEN_2: Piece = Piece { uv: [0.08545, 0.86816, 0.15942, 0.90967], aspect: 3.5647 };
pub const HYGROPHILA: Piece = Piece { uv: [0.56982, 0.00391, 0.64111, 0.31201], aspect: 0.4628 };
pub const LANTERN: Piece = Piece { uv: [0.09106, 0.00391, 0.21216, 0.44580], aspect: 0.5481 };
pub const LEAF_1: Piece = Piece { uv: [0.27661, 0.00391, 0.33081, 0.34814], aspect: 0.3149 };
pub const LEAF_2: Piece = Piece { uv: [0.48901, 0.00391, 0.52710, 0.32178], aspect: 0.2396 };
pub const LEAF_3: Piece = Piece { uv: [0.21606, 0.00391, 0.27271, 0.35693], aspect: 0.3209 };
pub const LEAF_4: Piece = Piece { uv: [0.64502, 0.00391, 0.69360, 0.31152], aspect: 0.3159 };
pub const LEAF_5: Piece = Piece { uv: [0.39404, 0.00391, 0.43506, 0.33740], aspect: 0.2460 };
pub const LEAF_6: Piece = Piece { uv: [0.43896, 0.00391, 0.48511, 0.32275], aspect: 0.2894 };
pub const LEAF_7: Piece = Piece { uv: [0.33472, 0.00391, 0.39014, 0.34326], aspect: 0.3266 };
pub const LEAF_8: Piece = Piece { uv: [0.53101, 0.00391, 0.56592, 0.32178], aspect: 0.2197 };
pub const LIMNOPHILA: Piece = Piece { uv: [0.77905, 0.00391, 0.86108, 0.31006], aspect: 0.5359 };
pub const LUDWIGIA: Piece = Piece { uv: [0.86499, 0.00391, 0.94775, 0.30518], aspect: 0.5494 };
pub const MOSS: Piece = Piece { uv: [0.39868, 0.57324, 0.49634, 0.69434], aspect: 1.6129 };
pub const ROTALA: Piece = Piece { uv: [0.69751, 0.00391, 0.77515, 0.31152], aspect: 0.5048 };
pub const SHOOT_1: Piece = Piece { uv: [0.17358, 0.57324, 0.24854, 0.76855], aspect: 0.7675 };
pub const SHOOT_2: Piece = Piece { uv: [0.09058, 0.57324, 0.16968, 0.77539], aspect: 0.7826 };
pub const SHOOT_3: Piece = Piece { uv: [0.00195, 0.57324, 0.08667, 0.77734], aspect: 0.8301 };
pub const SHOOT_4: Piece = Piece { uv: [0.25244, 0.57324, 0.30127, 0.70996], aspect: 0.7143 };
pub const STAUROGYNE: Piece = Piece { uv: [0.58667, 0.57324, 0.66162, 0.68213], aspect: 1.3767 };
pub const TURF_1: Piece = Piece { uv: [0.32886, 0.78516, 0.65015, 0.85693], aspect: 8.9524 };
pub const TURF_2: Piece = Piece { uv: [0.00195, 0.78516, 0.32495, 0.86035], aspect: 8.5909 };
pub const TURF_3: Piece = Piece { uv: [0.65405, 0.78516, 0.97656, 0.84814], aspect: 10.2403 };
pub const TURF_4: Piece = Piece { uv: [0.66553, 0.57324, 0.98682, 0.65381], aspect: 7.9758 };
