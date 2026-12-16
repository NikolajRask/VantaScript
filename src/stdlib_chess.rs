//! Native `chess` stdlib module — rules engine for a hotseat chess UI.
//!
//! Import with:
//! ```vnt
//! import chess from "chess"
//! var game = chess.new()
//! var moves = chess.moves_from(game, "e2")
//! chess.move(game, "e2", "e4")
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::Value;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

pub const CHESS_MODULE_KEY: &str = "vanta:stdlib:chess";

pub const CHESS_EXPORTS: &[&str] = &[
    "new",
    "reset",
    "board",
    "turn",
    "piece",
    "moves_from",
    "move",
    "in_check",
    "status",
    "fen",
    "square",
];

pub fn chess_export_set() -> HashSet<String> {
    CHESS_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_chess_function(name: &str) -> bool {
    CHESS_EXPORTS.contains(&name)
}

pub fn call_chess(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "new" => chess_new(values),
        "reset" => chess_reset(values),
        "board" => chess_board(values),
        "turn" => chess_turn(values),
        "piece" => chess_piece(values),
        "moves_from" => chess_moves_from(values),
        "move" => chess_move(values),
        "in_check" => chess_in_check(values),
        "status" => chess_status(values),
        "fen" => chess_fen(values),
        "square" => chess_square(values),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `chess`"),
            1,
            1,
        )),
    }
}

// ─── Types ───────────────────────────────────────────────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Color {
    White,
    Black,
}

impl Color {
    fn opposite(self) -> Color {
        match self {
            Color::White => Color::Black,
            Color::Black => Color::White,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Color::White => "white",
            Color::Black => "black",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PieceKind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Piece {
    color: Color,
    kind: PieceKind,
}

impl Piece {
    fn code(self) -> String {
        let c = match self.color {
            Color::White => 'w',
            Color::Black => 'b',
        };
        let k = match self.kind {
            PieceKind::Pawn => 'p',
            PieceKind::Knight => 'n',
            PieceKind::Bishop => 'b',
            PieceKind::Rook => 'r',
            PieceKind::Queen => 'q',
            PieceKind::King => 'k',
        };
        format!("{c}{k}")
    }

    fn letter(self) -> char {
        let ch = match self.kind {
            PieceKind::Pawn => 'P',
            PieceKind::Knight => 'N',
            PieceKind::Bishop => 'B',
            PieceKind::Rook => 'R',
            PieceKind::Queen => 'Q',
            PieceKind::King => 'K',
        };
        match self.color {
            Color::White => ch,
            Color::Black => ch.to_ascii_lowercase(),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct CastlingRights {
    white_king: bool,
    white_queen: bool,
    black_king: bool,
    black_queen: bool,
}

impl Default for CastlingRights {
    fn default() -> Self {
        Self {
            white_king: true,
            white_queen: true,
            black_king: true,
            black_queen: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Move {
    from: u8,
    to: u8,
    promotion: Option<PieceKind>,
}

#[derive(Clone)]
struct Game {
    board: [Option<Piece>; 64],
    turn: Color,
    castling: CastlingRights,
    ep: Option<u8>,
    halfmove: u32,
    fullmove: u32,
}

// ─── Registry ────────────────────────────────────────────────────────────────

struct ChessRegistry {
    next_id: i64,
    games: HashMap<i64, Game>,
}

impl ChessRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            games: HashMap::new(),
        }
    }
}

thread_local! {
    static REGISTRY: RefCell<ChessRegistry> = RefCell::new(ChessRegistry::new());
}

fn with_registry<F, R>(f: F) -> Result<R>
where
    F: FnOnce(&mut ChessRegistry) -> Result<R>,
{
    REGISTRY.with(|cell| {
        let mut reg = cell.borrow_mut();
        f(&mut reg)
    })
}

fn with_game<F, R>(id: i64, f: F) -> Result<R>
where
    F: FnOnce(&mut Game) -> Result<R>,
{
    with_registry(|reg| {
        let game = reg
            .games
            .get_mut(&id)
            .ok_or_else(|| VantaError::new(format!("chess: unknown game id `{id}`"), 1, 1))?;
        f(game)
    })
}

fn game_handle(id: i64) -> Value {
    let mut fields = HashMap::new();
    fields.insert("id".into(), Value::Number(id));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn as_game_id(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Object { fields, .. } => match fields.get("id") {
            Some(Value::Number(n)) => Ok(*n),
            Some(other) => Err(VantaError::new(
                format!(
                    "`{name}` game handle field `id` expected int, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
            None => Err(VantaError::new(
                format!("`{name}` expected game handle with `id` field"),
                1,
                1,
            )),
        },
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected game handle object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn expect_arity(name: &str, values: &[Value], min: usize, max: usize) -> Result<()> {
    if values.len() < min || values.len() > max {
        if min == max {
            return Err(VantaError::new(
                format!("`{name}` expected {min} argument(s), got {}", values.len()),
                1,
                1,
            ));
        }
        return Err(VantaError::new(
            format!(
                "`{name}` expected {min} to {max} argument(s), got {}",
                values.len()
            ),
            1,
            1,
        ));
    }
    Ok(())
}

fn as_i64(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Number(n) => Ok(*n),
        Value::Float(n) => Ok(*n as i64),
        other => Err(VantaError::new(
            format!("`{name}` expected number, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn result_obj(ok: bool, message: &str) -> Value {
    let mut fields = HashMap::new();
    fields.insert("ok".into(), Value::Bool(ok));
    fields.insert("message".into(), Value::String(message.to_string()));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

// ─── Board helpers ───────────────────────────────────────────────────────────

fn sq_file(sq: u8) -> u8 {
    sq % 8
}
fn sq_rank(sq: u8) -> u8 {
    sq / 8
}
fn make_sq(file: u8, rank: u8) -> u8 {
    rank * 8 + file
}

fn parse_square(name: &str, value: &Value) -> Result<u8> {
    match value {
        Value::Number(n) => {
            if *n < 0 || *n > 63 {
                return Err(VantaError::new(
                    format!("`{name}` square index must be 0..=63"),
                    1,
                    1,
                ));
            }
            Ok(*n as u8)
        }
        Value::String(s) => parse_square_name(name, s),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected square string or int, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn parse_square_name(name: &str, s: &str) -> Result<u8> {
    let bytes = s.as_bytes();
    if bytes.len() != 2 {
        return Err(VantaError::new(
            format!("`{name}` invalid square `{s}` (expected like e2)"),
            1,
            1,
        ));
    }
    let file = bytes[0].to_ascii_lowercase();
    let rank = bytes[1];
    if !(b'a'..=b'h').contains(&file) || !(b'1'..=b'8').contains(&rank) {
        return Err(VantaError::new(
            format!("`{name}` invalid square `{s}`"),
            1,
            1,
        ));
    }
    Ok(make_sq(file - b'a', rank - b'1'))
}

fn square_name(sq: u8) -> String {
    let file = (b'a' + sq_file(sq)) as char;
    let rank = (b'1' + sq_rank(sq)) as char;
    format!("{file}{rank}")
}

fn starting_position() -> Game {
    let mut board = [None; 64];
    let back = [
        PieceKind::Rook,
        PieceKind::Knight,
        PieceKind::Bishop,
        PieceKind::Queen,
        PieceKind::King,
        PieceKind::Bishop,
        PieceKind::Knight,
        PieceKind::Rook,
    ];
    for (i, kind) in back.iter().enumerate() {
        board[i] = Some(Piece {
            color: Color::White,
            kind: *kind,
        });
        board[56 + i] = Some(Piece {
            color: Color::Black,
            kind: *kind,
        });
    }
    for i in 0..8 {
        board[8 + i] = Some(Piece {
            color: Color::White,
            kind: PieceKind::Pawn,
        });
        board[48 + i] = Some(Piece {
            color: Color::Black,
            kind: PieceKind::Pawn,
        });
    }
    Game {
        board,
        turn: Color::White,
        castling: CastlingRights::default(),
        ep: None,
        halfmove: 0,
        fullmove: 1,
    }
}

fn find_king(game: &Game, color: Color) -> Option<u8> {
    for (i, p) in game.board.iter().enumerate() {
        if let Some(piece) = p {
            if piece.color == color && piece.kind == PieceKind::King {
                return Some(i as u8);
            }
        }
    }
    None
}

fn square_attacked(game: &Game, sq: u8, by: Color) -> bool {
    // Pawns
    let rank = sq_rank(sq) as i8;
    let file = sq_file(sq) as i8;
    let pawn_dir = match by {
        Color::White => 1i8,
        Color::Black => -1i8,
    };
    for df in [-1i8, 1] {
        let f = file + df;
        let r = rank - pawn_dir;
        if (0..8).contains(&f) && (0..8).contains(&r) {
            let s = make_sq(f as u8, r as u8);
            if let Some(p) = game.board[s as usize] {
                if p.color == by && p.kind == PieceKind::Pawn {
                    return true;
                }
            }
        }
    }

    // Knights
    const KNIGHT: [(i8, i8); 8] = [
        (1, 2),
        (2, 1),
        (2, -1),
        (1, -2),
        (-1, -2),
        (-2, -1),
        (-2, 1),
        (-1, 2),
    ];
    for (df, dr) in KNIGHT {
        let f = file + df;
        let r = rank + dr;
        if (0..8).contains(&f) && (0..8).contains(&r) {
            let s = make_sq(f as u8, r as u8);
            if let Some(p) = game.board[s as usize] {
                if p.color == by && p.kind == PieceKind::Knight {
                    return true;
                }
            }
        }
    }

    // King
    for dr in -1i8..=1 {
        for df in -1i8..=1 {
            if df == 0 && dr == 0 {
                continue;
            }
            let f = file + df;
            let r = rank + dr;
            if (0..8).contains(&f) && (0..8).contains(&r) {
                let s = make_sq(f as u8, r as u8);
                if let Some(p) = game.board[s as usize] {
                    if p.color == by && p.kind == PieceKind::King {
                        return true;
                    }
                }
            }
        }
    }

    // Sliding: bishop/queen diagonals, rook/queen orthogonals
    const BISHOP_DIR: [(i8, i8); 4] = [(1, 1), (1, -1), (-1, 1), (-1, -1)];
    const ROOK_DIR: [(i8, i8); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

    for (df, dr) in BISHOP_DIR {
        let mut f = file + df;
        let mut r = rank + dr;
        while (0..8).contains(&f) && (0..8).contains(&r) {
            let s = make_sq(f as u8, r as u8);
            if let Some(p) = game.board[s as usize] {
                if p.color == by && (p.kind == PieceKind::Bishop || p.kind == PieceKind::Queen) {
                    return true;
                }
                break;
            }
            f += df;
            r += dr;
        }
    }
    for (df, dr) in ROOK_DIR {
        let mut f = file + df;
        let mut r = rank + dr;
        while (0..8).contains(&f) && (0..8).contains(&r) {
            let s = make_sq(f as u8, r as u8);
            if let Some(p) = game.board[s as usize] {
                if p.color == by && (p.kind == PieceKind::Rook || p.kind == PieceKind::Queen) {
                    return true;
                }
                break;
            }
            f += df;
            r += dr;
        }
    }

    false
}

fn in_check(game: &Game, color: Color) -> bool {
    match find_king(game, color) {
        Some(k) => square_attacked(game, k, color.opposite()),
        None => false,
    }
}

fn apply_move(game: &mut Game, mv: Move) {
    let piece = game.board[mv.from as usize].expect("move from empty");
    let mut halfmove_reset = piece.kind == PieceKind::Pawn;
    if game.board[mv.to as usize].is_some() {
        halfmove_reset = true;
    }

    // En passant capture
    if piece.kind == PieceKind::Pawn {
        if let Some(ep) = game.ep {
            if mv.to == ep && game.board[mv.to as usize].is_none() {
                let cap = if piece.color == Color::White {
                    mv.to - 8
                } else {
                    mv.to + 8
                };
                game.board[cap as usize] = None;
                halfmove_reset = true;
            }
        }
    }

    game.board[mv.to as usize] = Some(piece);
    game.board[mv.from as usize] = None;

    // Promotion (auto-queen if unspecified)
    if piece.kind == PieceKind::Pawn {
        let promo_rank = match piece.color {
            Color::White => 7,
            Color::Black => 0,
        };
        if sq_rank(mv.to) == promo_rank {
            let kind = mv.promotion.unwrap_or(PieceKind::Queen);
            game.board[mv.to as usize] = Some(Piece {
                color: piece.color,
                kind,
            });
        }
    }

    // Castling rook move
    if piece.kind == PieceKind::King {
        let rank = sq_rank(mv.from);
        if mv.from == make_sq(4, rank) && mv.to == make_sq(6, rank) {
            // king side
            game.board[make_sq(5, rank) as usize] = game.board[make_sq(7, rank) as usize];
            game.board[make_sq(7, rank) as usize] = None;
        } else if mv.from == make_sq(4, rank) && mv.to == make_sq(2, rank) {
            // queen side
            game.board[make_sq(3, rank) as usize] = game.board[make_sq(0, rank) as usize];
            game.board[make_sq(0, rank) as usize] = None;
        }
    }

    // Update castling rights
    match (piece.color, piece.kind, mv.from) {
        (Color::White, PieceKind::King, _) => {
            game.castling.white_king = false;
            game.castling.white_queen = false;
        }
        (Color::Black, PieceKind::King, _) => {
            game.castling.black_king = false;
            game.castling.black_queen = false;
        }
        (Color::White, PieceKind::Rook, 0) => game.castling.white_queen = false,
        (Color::White, PieceKind::Rook, 7) => game.castling.white_king = false,
        (Color::Black, PieceKind::Rook, 56) => game.castling.black_queen = false,
        (Color::Black, PieceKind::Rook, 63) => game.castling.black_king = false,
        _ => {}
    }
    match mv.to {
        0 => game.castling.white_queen = false,
        7 => game.castling.white_king = false,
        56 => game.castling.black_queen = false,
        63 => game.castling.black_king = false,
        _ => {}
    }

    // EP target
    game.ep = None;
    if piece.kind == PieceKind::Pawn {
        let from_r = sq_rank(mv.from) as i8;
        let to_r = sq_rank(mv.to) as i8;
        if (to_r - from_r).abs() == 2 {
            game.ep = Some(make_sq(sq_file(mv.from), ((from_r + to_r) / 2) as u8));
        }
    }

    if halfmove_reset {
        game.halfmove = 0;
    } else {
        game.halfmove += 1;
    }

    if game.turn == Color::Black {
        game.fullmove += 1;
    }
    game.turn = game.turn.opposite();
}

fn gen_pseudo(game: &Game, from: u8) -> Vec<Move> {
    let Some(piece) = game.board[from as usize] else {
        return Vec::new();
    };
    if piece.color != game.turn {
        return Vec::new();
    }

    let mut moves = Vec::new();
    let file = sq_file(from) as i8;
    let rank = sq_rank(from) as i8;

    let push = |moves: &mut Vec<Move>, to: u8, promo: Option<PieceKind>| {
        moves.push(Move {
            from,
            to,
            promotion: promo,
        });
    };

    let add_promo = |moves: &mut Vec<Move>, to: u8, color: Color| {
        let promo_rank = match color {
            Color::White => 7,
            Color::Black => 0,
        };
        if sq_rank(to) == promo_rank {
            // Auto-queen only for API simplicity; still record as queen promo.
            push(moves, to, Some(PieceKind::Queen));
        } else {
            push(moves, to, None);
        }
    };

    match piece.kind {
        PieceKind::Pawn => {
            let dir = match piece.color {
                Color::White => 1i8,
                Color::Black => -1i8,
            };
            let start_rank = match piece.color {
                Color::White => 1,
                Color::Black => 6,
            };
            let r1 = rank + dir;
            if (0..8).contains(&r1) {
                let to = make_sq(file as u8, r1 as u8);
                if game.board[to as usize].is_none() {
                    add_promo(&mut moves, to, piece.color);
                    if rank == start_rank {
                        let r2 = rank + 2 * dir;
                        let to2 = make_sq(file as u8, r2 as u8);
                        if game.board[to2 as usize].is_none() {
                            push(&mut moves, to2, None);
                        }
                    }
                }
            }
            for df in [-1i8, 1] {
                let f = file + df;
                let r = rank + dir;
                if !(0..8).contains(&f) || !(0..8).contains(&r) {
                    continue;
                }
                let to = make_sq(f as u8, r as u8);
                if let Some(target) = game.board[to as usize] {
                    if target.color != piece.color {
                        add_promo(&mut moves, to, piece.color);
                    }
                } else if game.ep == Some(to) {
                    push(&mut moves, to, None);
                }
            }
        }
        PieceKind::Knight => {
            const D: [(i8, i8); 8] = [
                (1, 2),
                (2, 1),
                (2, -1),
                (1, -2),
                (-1, -2),
                (-2, -1),
                (-2, 1),
                (-1, 2),
            ];
            for (df, dr) in D {
                let f = file + df;
                let r = rank + dr;
                if !(0..8).contains(&f) || !(0..8).contains(&r) {
                    continue;
                }
                let to = make_sq(f as u8, r as u8);
                match game.board[to as usize] {
                    Some(p) if p.color == piece.color => {}
                    _ => push(&mut moves, to, None),
                }
            }
        }
        PieceKind::Bishop | PieceKind::Rook | PieceKind::Queen => {
            let mut dirs = Vec::new();
            if piece.kind != PieceKind::Rook {
                dirs.extend([(1i8, 1i8), (1, -1), (-1, 1), (-1, -1)]);
            }
            if piece.kind != PieceKind::Bishop {
                dirs.extend([(1i8, 0i8), (-1, 0), (0, 1), (0, -1)]);
            }
            for (df, dr) in dirs {
                let mut f = file + df;
                let mut r = rank + dr;
                while (0..8).contains(&f) && (0..8).contains(&r) {
                    let to = make_sq(f as u8, r as u8);
                    match game.board[to as usize] {
                        None => push(&mut moves, to, None),
                        Some(p) if p.color != piece.color => {
                            push(&mut moves, to, None);
                            break;
                        }
                        Some(_) => break,
                    }
                    f += df;
                    r += dr;
                }
            }
        }
        PieceKind::King => {
            for dr in -1i8..=1 {
                for df in -1i8..=1 {
                    if df == 0 && dr == 0 {
                        continue;
                    }
                    let f = file + df;
                    let r = rank + dr;
                    if !(0..8).contains(&f) || !(0..8).contains(&r) {
                        continue;
                    }
                    let to = make_sq(f as u8, r as u8);
                    match game.board[to as usize] {
                        Some(p) if p.color == piece.color => {}
                        _ => push(&mut moves, to, None),
                    }
                }
            }
            // Castling
            let can_castle = |game: &Game, king_side: bool| -> bool {
                let (k_ok, q_ok) = match piece.color {
                    Color::White => (game.castling.white_king, game.castling.white_queen),
                    Color::Black => (game.castling.black_king, game.castling.black_queen),
                };
                if king_side && !k_ok {
                    return false;
                }
                if !king_side && !q_ok {
                    return false;
                }
                let rank = sq_rank(from);
                if in_check(game, piece.color) {
                    return false;
                }
                if king_side {
                    if game.board[make_sq(5, rank) as usize].is_some()
                        || game.board[make_sq(6, rank) as usize].is_some()
                    {
                        return false;
                    }
                    if square_attacked(game, make_sq(5, rank), piece.color.opposite())
                        || square_attacked(game, make_sq(6, rank), piece.color.opposite())
                    {
                        return false;
                    }
                    true
                } else {
                    if game.board[make_sq(1, rank) as usize].is_some()
                        || game.board[make_sq(2, rank) as usize].is_some()
                        || game.board[make_sq(3, rank) as usize].is_some()
                    {
                        return false;
                    }
                    if square_attacked(game, make_sq(3, rank), piece.color.opposite())
                        || square_attacked(game, make_sq(2, rank), piece.color.opposite())
                    {
                        return false;
                    }
                    true
                }
            };
            if can_castle(game, true) {
                push(&mut moves, make_sq(6, sq_rank(from)), None);
            }
            if can_castle(game, false) {
                push(&mut moves, make_sq(2, sq_rank(from)), None);
            }
        }
    }

    moves
}

fn legal_moves(game: &Game) -> Vec<Move> {
    let mut out = Vec::new();
    for from in 0u8..64 {
        for mv in gen_pseudo(game, from) {
            let mut g = game.clone();
            apply_move(&mut g, mv);
            // After apply_move, turn flips; check the side that just moved.
            if !in_check(&g, game.turn) {
                out.push(mv);
            }
        }
    }
    out
}

fn legal_from(game: &Game, from: u8) -> Vec<Move> {
    legal_moves(game)
        .into_iter()
        .filter(|m| m.from == from)
        .collect()
}

fn game_status(game: &Game) -> &'static str {
    let moves = legal_moves(game);
    if moves.is_empty() {
        if in_check(game, game.turn) {
            "checkmate"
        } else {
            "stalemate"
        }
    } else if game.halfmove >= 100 {
        "draw"
    } else {
        "playing"
    }
}

fn to_fen(game: &Game) -> String {
    let mut parts = Vec::new();
    for rank in (0..8).rev() {
        let mut empty = 0;
        let mut row = String::new();
        for file in 0..8 {
            let sq = make_sq(file, rank);
            match game.board[sq as usize] {
                None => empty += 1,
                Some(p) => {
                    if empty > 0 {
                        row.push(char::from_digit(empty, 10).unwrap());
                        empty = 0;
                    }
                    row.push(p.letter());
                }
            }
        }
        if empty > 0 {
            row.push(char::from_digit(empty, 10).unwrap());
        }
        parts.push(row);
    }
    let board = parts.join("/");
    let turn = match game.turn {
        Color::White => 'w',
        Color::Black => 'b',
    };
    let mut castle = String::new();
    if game.castling.white_king {
        castle.push('K');
    }
    if game.castling.white_queen {
        castle.push('Q');
    }
    if game.castling.black_king {
        castle.push('k');
    }
    if game.castling.black_queen {
        castle.push('q');
    }
    if castle.is_empty() {
        castle.push('-');
    }
    let ep = match game.ep {
        Some(sq) => square_name(sq),
        None => "-".to_string(),
    };
    format!(
        "{board} {turn} {castle} {ep} {} {}",
        game.halfmove, game.fullmove
    )
}

fn move_to_value(mv: Move) -> Value {
    let mut fields = HashMap::new();
    fields.insert("from".into(), Value::String(square_name(mv.from)));
    fields.insert("to".into(), Value::String(square_name(mv.to)));
    fields.insert("from_sq".into(), Value::Number(mv.from as i64));
    fields.insert("to_sq".into(), Value::Number(mv.to as i64));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

// ─── API ─────────────────────────────────────────────────────────────────────

fn chess_new(values: &[Value]) -> Result<Value> {
    expect_arity("chess.new", values, 0, 0)?;
    with_registry(|reg| {
        let id = reg.next_id;
        reg.next_id += 1;
        reg.games.insert(id, starting_position());
        Ok(game_handle(id))
    })
}

fn chess_reset(values: &[Value]) -> Result<Value> {
    expect_arity("chess.reset", values, 1, 1)?;
    let id = as_game_id("chess.reset", &values[0])?;
    with_game(id, |g| {
        *g = starting_position();
        Ok(Value::Null)
    })
}

fn chess_board(values: &[Value]) -> Result<Value> {
    expect_arity("chess.board", values, 1, 1)?;
    let id = as_game_id("chess.board", &values[0])?;
    with_game(id, |g| {
        let mut cells = Vec::with_capacity(64);
        for i in 0..64 {
            let s = match g.board[i] {
                Some(p) => p.code(),
                None => String::new(),
            };
            cells.push(Value::String(s));
        }
        Ok(Value::Array(cells))
    })
}

fn chess_turn(values: &[Value]) -> Result<Value> {
    expect_arity("chess.turn", values, 1, 1)?;
    let id = as_game_id("chess.turn", &values[0])?;
    with_game(id, |g| Ok(Value::String(g.turn.name().to_string())))
}

fn chess_piece(values: &[Value]) -> Result<Value> {
    expect_arity("chess.piece", values, 2, 2)?;
    let id = as_game_id("chess.piece", &values[0])?;
    let sq = parse_square("chess.piece", &values[1])?;
    with_game(id, |g| {
        let s = match g.board[sq as usize] {
            Some(p) => p.code(),
            None => String::new(),
        };
        Ok(Value::String(s))
    })
}

fn chess_moves_from(values: &[Value]) -> Result<Value> {
    expect_arity("chess.moves_from", values, 2, 2)?;
    let id = as_game_id("chess.moves_from", &values[0])?;
    let sq = parse_square("chess.moves_from", &values[1])?;
    with_game(id, |g| {
        let moves = legal_from(g, sq);
        Ok(Value::Array(moves.into_iter().map(move_to_value).collect()))
    })
}

fn chess_move(values: &[Value]) -> Result<Value> {
    expect_arity("chess.move", values, 3, 3)?;
    let id = as_game_id("chess.move", &values[0])?;
    let from = parse_square("chess.move", &values[1])?;
    let to = parse_square("chess.move", &values[2])?;
    with_game(id, |g| {
        let legal = legal_from(g, from);
        match legal.into_iter().find(|m| m.to == to) {
            Some(mv) => {
                apply_move(g, mv);
                Ok(result_obj(true, "ok"))
            }
            None => Ok(result_obj(false, "illegal move")),
        }
    })
}

fn chess_in_check(values: &[Value]) -> Result<Value> {
    expect_arity("chess.in_check", values, 1, 1)?;
    let id = as_game_id("chess.in_check", &values[0])?;
    with_game(id, |g| Ok(Value::Bool(in_check(g, g.turn))))
}

fn chess_status(values: &[Value]) -> Result<Value> {
    expect_arity("chess.status", values, 1, 1)?;
    let id = as_game_id("chess.status", &values[0])?;
    with_game(id, |g| Ok(Value::String(game_status(g).to_string())))
}

fn chess_fen(values: &[Value]) -> Result<Value> {
    expect_arity("chess.fen", values, 1, 1)?;
    let id = as_game_id("chess.fen", &values[0])?;
    with_game(id, |g| Ok(Value::String(to_fen(g))))
}

fn chess_square(values: &[Value]) -> Result<Value> {
    expect_arity("chess.square", values, 1, 2)?;
    if values.len() == 1 {
        let sq = parse_square("chess.square", &values[0])?;
        Ok(Value::String(square_name(sq)))
    } else {
        let file = as_i64("chess.square", &values[0])?;
        let rank = as_i64("chess.square", &values[1])?;
        if !(0..=7).contains(&file) || !(0..=7).contains(&rank) {
            return Err(VantaError::new(
                "`chess.square` file/rank must be 0..=7",
                1,
                1,
            ));
        }
        Ok(Value::Number(make_sq(file as u8, rank as u8) as i64))
    }
}
