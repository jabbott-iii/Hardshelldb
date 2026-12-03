# Subsystem: `hardshell-wire`

`hardshell-wire` decodes and encodes the messages of version 3.0 of PostgreSQL's frontend/backend
protocol: the bytes that `psql` and PostgreSQL drivers exchange with a server over a socket. It will
be a pure codec. It will read from and write to byte buffers, never from a socket, so it can be
tested and fuzzed without a network. It will guarantee that no input, however malformed or
oversized, makes it panic, allocate beyond its limits, or loop without consuming input: every byte
sequence either decodes to a message, asks for more bytes, or fails with a protocol error. ADR-0021
(the server speaks protocol 3.0) chose the protocol. ADR-0005 (no `unsafe` code) keeps the decoder
in safe Rust, and it follows the pattern of ADR-0016 (a hand-written parser with limits): parse
once, at the boundary, under limits with named defaults.

## Why a pure codec

The server's connection handling has two hard parts: getting the bytes right, and getting the
state machine right (which message may come when, what to send back, how errors and transactions
interact). Keeping them apart means the byte-level code, which faces hostile input before a client
has even logged in, is small, has no I/O, and can be fuzzed millions of times without sockets or
threads. The server (`subsystems/server.md`) owns the state machine and the socket.

The alternative was to read fields straight from the socket as the state machine needs them. That
is shorter, but it mixes parsing with I/O, so a slow or malicious client could hold a half-parsed
message and a fuzzer would need a fake socket. The cost of the pure codec is one extra copy: the
server reads a whole message into a buffer before decoding it.

## Framing (M11.2)

PostgreSQL's documentation, "Frontend/Backend Protocol", defines two kinds of framing:

- **Initial messages**, the first a client sends: an `Int32` length that counts itself, then an
  `Int32` code, then the body. The code distinguishes the startup message (protocol version
  `196608`, that is, 3.0 as major version 3 in the high 16 bits and minor version 0 in the low 16
  bits), `SSLRequest` (`80877103`), `GSSENCRequest` (`80877104`), and `CancelRequest`
  (`80877102`).
- **Regular messages**, every message after that: one type byte, then an `Int32` length that
  counts itself but not the type byte, then the body.

All integers are big-endian (network byte order). Strings are null-terminated. A decoder returns
one of three results: a complete message and the number of bytes it used; `Incomplete`, with the
number of bytes it needs; or an error. It never reads past the length the message declares, and
it checks the declared length against the limits before asking for more bytes, so a client can't
make the server wait for, or buffer, a 2 GB message.

Planned in M11.2; the code settles the details.

```rust
pub enum Decoded<M> {
    Complete { message: M, consumed: usize },
    Incomplete { needed: usize },
}

pub fn decode_initial(buf: &[u8], limits: &Limits) -> Result<Decoded<Initial<'_>>, WireError>;
pub fn decode_frontend(buf: &[u8], limits: &Limits) -> Result<Decoded<Frontend<'_>>, WireError>;
pub fn encode_backend(message: &Backend<'_>, out: &mut Vec<u8>);

// The reverse direction, for the server's tests and for round-trip property tests.
pub fn encode_frontend(message: &Frontend<'_>, out: &mut Vec<u8>);
pub fn decode_backend(buf: &[u8], limits: &Limits) -> Result<Decoded<Backend<'_>>, WireError>;
```

Decoded messages borrow strings and byte fields from the buffer instead of copying them. Several
type bytes mean different things in each direction (`D` is `Describe` from a client and `DataRow`
from a server), which is why the frontend and backend messages are separate enums.

## Initial messages (M11.2)

- **Startup message:** the protocol version, then pairs of null-terminated name and value strings,
  ended by a zero byte. The decoder returns the version and the pairs, and rejects a missing
  terminator, an odd number of strings, a repeated name, or a pair count over the limit. Which
  names are required (`user`) and which values are allowed is the server's job.
- **`SSLRequest`** and **`GSSENCRequest`:** no body; the server answers with one byte.
- **`CancelRequest`:** a process ID and a secret key, each an `Int32` in protocol 3.0.

## Frontend and backend messages (M11.2)

The codec covers every message the server will send or accept in protocol 3.0:

| Group | From the client | From the server |
| :- | :- | :- |
| Authentication | `PasswordMessage`, `SASLInitialResponse`, `SASLResponse` (all type `p`) | `AuthenticationOk`, `AuthenticationSASL`, `AuthenticationSASLContinue`, `AuthenticationSASLFinal` |
| Session | `Terminate` | `ParameterStatus`, `BackendKeyData`, `ReadyForQuery`, `NegotiateProtocolVersion` |
| Simple query | `Query` | `RowDescription`, `DataRow`, `CommandComplete`, `EmptyQueryResponse` |
| Extended query | `Parse`, `Bind`, `Describe`, `Execute`, `Close`, `Sync`, `Flush` | `ParseComplete`, `BindComplete`, `CloseComplete`, `ParameterDescription`, `NoData`, `PortalSuspended` |
| `COPY` | `CopyData`, `CopyDone`, `CopyFail` | `CopyInResponse`, `CopyOutResponse`, `CopyData`, `CopyDone` |
| Errors | — | `ErrorResponse`, `NoticeResponse` |

- The three `p` messages share one type byte; which one it is depends on the authentication
  step. The decoder returns the body as bytes, and helper functions decode it as a
  `SASLInitialResponse` (a mechanism name, then an `Int32` length and the data, with `-1` for
  none) or as a `SASLResponse` once the server knows which to expect.
- `Bind` carries parameter format codes, parameter values (each an `Int32` length, `-1` for
  `NULL`, then the bytes), and result format codes. A format code other than 0 (text) or 1
  (binary), or a count of format codes other than 0, 1, or the number of values, is a protocol
  error.
- Messages the server won't support, such as `FunctionCall` (type `F`), decode to an
  `Unsupported` variant with their type byte, so the server can answer with `0A000`
  (`feature_not_supported`) instead of a protocol error.
- `ErrorResponse` and `NoticeResponse` are a list of fields, each a one-byte code and a string,
  ended by a zero byte. The encoder writes the fields the server fills: `S` and `V` (severity),
  `C` (the SQLSTATE code), `M` (message), and, when present, `D` (detail), `H` (hint), `P`
  (position), `s`, `t`, `c`, `d`, and `n` (the schema, table, column, data type, and constraint
  names).
- Every string must be valid UTF-8, because the server supports only the `UTF8` client encoding;
  invalid bytes fail with `22021` (`character_not_in_repertoire`).

## Limits (M11.2)

Planned in M11.2; the code settles the details.

```rust
pub struct Limits {
    pub max_startup_size: u32,   // 10,000 bytes, as PostgreSQL's server allows
    pub max_message_size: u32,   // the server's max_message_size setting; 64 MiB by default
    pub max_parameters: u16,     // 65,535, the most an Int16 count can hold
    pub max_startup_pairs: u16,  // 64 name and value pairs
}
```

- A declared length below the minimum for its message (4 bytes for a regular message, 8 for an
  initial one) or above its limit fails at once with `08P01` (`protocol_violation`), before any
  buffering.
- Every count read from the input (parameters, format codes, fields, columns) is checked against
  the bytes that remain before anything is allocated for it, so a message that claims 65,535
  parameters in 20 bytes fails instead of allocating.
- A message whose fields end before its declared length, or run past it, fails with `08P01`.
- Unknown type bytes fail with `08P01`, except the known unsupported ones above.

## Errors (M11.2)

`WireError` is the crate's one error enum, and each variant maps to a SQLSTATE code: `08P01` for
malformed framing, lengths, and counts; `22021` for invalid UTF-8; and `0A000` for an unsupported
protocol version or message. Each variant names the message type and the byte offset where the
problem was found, for the server's log.

## Invariants

1. For every input buffer, `decode_initial` and `decode_frontend` return without panicking, and
   `Complete` never reports more bytes consumed than the buffer holds.
2. A decoder allocates at most a constant amount beyond the bytes it consumes; no count from the
   input sizes an allocation before it is checked against the remaining bytes.
3. A declared length outside the limits fails before the decoder asks for more bytes.
4. For every message `m` the codec supports, decoding `encode(m)` gives back `m`, using exactly the
   bytes `encode` wrote.
5. Feeding a valid stream one byte at a time gives the same messages as feeding it whole.
6. Every `WireError` maps to a SQLSTATE code.

## Tests

- **Round trip (M11.2).** A property test generates every message type with random field values
  (seeded `Pcg32`) and checks invariant 4 in both directions.
- **Split input (M11.2).** A property test cuts a valid stream of several messages at every
  position and checks invariant 5.
- **Known bytes (M11.2).** Unit tests decode byte sequences written out from PostgreSQL's "Message
  Formats" documentation, such as an `SSLRequest` and a startup message with `user` and
  `database`, and check each field.
- **Hostile input (M11.2).** Unit tests cover lengths of 0, 3, and 2^31 − 1, counts larger than the
  remaining bytes, missing terminators, an odd number of startup strings, invalid UTF-8, and
  unknown type bytes, each with its exact `WireError` and SQLSTATE (invariants 3 and 6).
- **Fuzzing (M11.2).** The fuzz target `wire` (`subsystems/xtask.md`) feeds mutated byte streams to
  `decode_initial` and `decode_frontend`, with seeds in `fuzz/corpus/wire/` captured from the
  round-trip test, and fails on a panic or a hang (invariants 1 and 2).
