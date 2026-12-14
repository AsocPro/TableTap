# Step 2: players and presence, server–client contract

This is the agreed interface for RULESETS.md §5 step 2. The server must implement it exactly, and the client codes against it. Names are canonical (snake_case on the server, camelCase in the TS bindings).

## Tables

**`games`** (public). Add these columns at the end:
- `owner: Identity`: the creator. For the seeded games 1 and 2, the module's own identity.
- `created_at: Timestamp`

**`player`** (public, new). One row per (identity, game).
- `id: u64` PK auto_inc
- `game_id: u64` btree index
- `identity: Identity` btree index
- `name: String`: trimmed, 1-32 characters.
- `color: String`: `#rrggbb`. The server picks one from a palette if the client sends an empty string.
- `online: bool`: true while at least one connection of this identity is connected.
- `joined_at: Timestamp`

**`cursor`** (public, new). One row per connection that has sent pointer input in a game.
- `connection_id: ConnectionId` PK
- `game_id: u64` btree index
- `identity: Identity`
- `x: f32`, `y: f32`: board coordinates.
- `pressed: bool`: true while the pointer is held down.
- `hover_unit: Option<u64>`: the unit under the pointer. Uses a cheap geometric test, no rapier.
- `updated_at: Timestamp`

**`action`**. Add at the end:
- `actor: Option<Identity>`: who did it. `None` for system rows.

## Types

```rust
#[derive(SpacetimeType)] pub enum PointerKind { Down, Move, Up, Cancel }
```

## Reducers

All return `Result<(), String>`.

| Reducer | Who may call | Effect |
|---|---|---|
| `create_game(name, description, player_name, color)` | anyone | Creates a game with `owner = sender`, seeds border walls only, and joins the caller as a player. Name is 1-64 characters. |
| `join_game(game_id, player_name, color)` | anyone | Creates or updates the caller's `player` row and sets `online = true`. Running it again renames or recolors. |
| `leave_game(game_id)` | player | Deletes the caller's player row, cursor rows and drag. |
| `pointer(game_id, kind: PointerKind, x: f32, y: f32)` | player | Replaces `handle_mouse_event`, with the same drag semantics: Down grabs, Move drags, and Up or Cancel releases the caller's drag. Every call also upserts the caller's `cursor` row: x, y, pressed, hover_unit. The row is written only when a value changed. Move is accepted while idle, because the server-side mouse stream must stay. |
| `add_*`, `delete_*`, `delete_at_coordinates`, `roll_dice`, `chat_message` | player of that game | Same as now. Log rows set `actor`. |
| `delete_all(game_id)` | game owner only | Same as now. |

- **Auth:** each reducer resolves `ctx.sender()` to a `player` row for that `game_id`. If there isn't one, it returns `Err("Not a player in this game")`.
- **Lifecycle:**
  - `client_connected` sets `online = true` on all of the identity's player rows.
  - `client_disconnected` deletes the cursor row for that connection and releases its drag. If the identity has no other open connection, it sets `online = false` on that identity's player rows. The server needs a private `connection` table (connection_id → identity) to know this.

## Server implementation notes

These don't change the interface above; they pin down details the client may rely on.

- `join_game` with an empty `color` keeps the caller's current color when they already joined, and otherwise picks the first palette color no other player in the game uses. Colors are stored lowercase.
- `create_game` trims `name` (1-64 characters) and `description` (at most 500 characters).
- Drag state is per **connection** (private `pointer_drag`, PK `connection_id`), like `cursor`. Two tabs of one identity drag independently, and `client_disconnected` releases exactly that connection's drag.
- `pointer` Down on a unit another pointer holds returns `Err`, so that call's cursor update is rolled back too. The next Move writes the cursor again.
- `hover_unit` is the topmost hit, taken as the highest unit id. Text units are never hovered; lines count within half their width + 3 board units.
- Each HTTP request (`/call`, and `/sql` with a token) is its own short-lived connection, so it cannot hold a cursor or a drag between requests.
- The seeded games 1 and 2 are owned by the module identity, so no client can `delete_all` them.

## Client behavior

- **Subscriptions:**
  - The start screen subscribes to `SELECT * FROM games`.
  - In a game, the client subscribes to `player` and `cursor` with `WHERE game_id = N`, in addition to the existing tables.
- **Start screen:**
  - Shows a list of games with a Join button for each, and a Create game form.
  - Asks for the player name and color, remembered in localStorage.
  - Calls `join_game` before entering the board. `?game=N` still joins directly, using the saved name.
- **Players panel:** a new tab listing players with a color swatch, name, online dot and an owner badge.
- **Cursors:**
  - The client draws every `cursor` row except its own connection's on a new top layer.
  - Each one shows as an arrow in the player's color with their name, plus a highlight ring on `hover_unit` when it is set.
  - Remote cursors may be interpolated cosmetically.
- **Input:**
  - Uses Pointer Events.
  - Coalesces moves to at most one per animation frame, sending the latest position.
  - Flushes any pending move before sending Down or Up.
  - Sends Cancel on `pointercancel`, window blur and `visibilitychange` → hidden.
  - Keeps sending moves while idle.
- **"Clear All"** is shown only to the owner. The server enforces this anyway.
