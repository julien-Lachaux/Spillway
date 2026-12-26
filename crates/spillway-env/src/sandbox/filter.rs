//! The system calls refused in a sandbox: they act on the kernel beyond the namespaces, and no build
//! needs them. A classic BPF program, as `seccomp(2)` takes it.
//!
//! They answer "not implemented", which programs take as an old kernel's answer.

/// `AUDIT_ARCH_*` and the numbers of: add_key, request_key, keyctl (the keyring of the session is
/// inherited, whatever the namespaces), perf_event_open, bpf, userfaultfd, io_uring_*.
#[cfg(target_arch = "x86_64")]
const CALLS: Option<(u32, [u32; 9])> =
    Some((0xc000_003e, [248, 249, 250, 298, 321, 323, 425, 426, 427]));
#[cfg(target_arch = "aarch64")]
const CALLS: Option<(u32, [u32; 9])> =
    Some((0xc000_00b7, [217, 218, 219, 241, 280, 282, 425, 426, 427]));
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const CALLS: Option<(u32, [u32; 9])> = None;

/// On x86-64, the calls of the x32 ABI have this bit: the same calls under other numbers.
const X32: u32 = 0x4000_0000;

const LOAD: u16 = 0x20; // BPF_LD | BPF_W | BPF_ABS
const IF_EQUAL: u16 = 0x15; // BPF_JMP | BPF_JEQ | BPF_K
const IF_AT_LEAST: u16 = 0x35; // BPF_JMP | BPF_JGE | BPF_K
const RETURN: u16 = 0x06; // BPF_RET | BPF_K
const NUMBER: u32 = 0; // in `struct seccomp_data`
const ARCHITECTURE: u32 = 4;
const ALLOW: u32 = 0x7fff_0000;
const NOT_IMPLEMENTED: u32 = 0x0005_0000 | 38; // SECCOMP_RET_ERRNO | ENOSYS

/// The program, or `None` on an architecture whose calls are not known here.
pub fn program() -> Option<Vec<u8>> {
    let (architecture, calls) = CALLS?;
    // Tests in order; each one that holds jumps to the refusal, which is the last instruction.
    let mut tests = vec![(IF_AT_LEAST, X32)];
    tests.extend(calls.map(|call| (IF_EQUAL, call)));
    let mut code: Vec<(u16, u8, u8, u32)> = Vec::new();
    let left = u8::try_from(tests.len()).ok()?;
    code.push((LOAD, 0, 0, ARCHITECTURE));
    // Another ABI (32-bit programs) has other numbers: all of it is refused.
    code.push((IF_EQUAL, 0, left + 2, architecture));
    code.push((LOAD, 0, 0, NUMBER));
    for (after, (test, value)) in (1..=left).rev().zip(tests) {
        code.push((test, after, 0, value));
    }
    code.push((RETURN, 0, 0, ALLOW));
    code.push((RETURN, 0, 0, NOT_IMPLEMENTED));
    let mut bytes = Vec::with_capacity(code.len() * 8);
    for (operation, yes, no, value) in code {
        bytes.extend(operation.to_ne_bytes());
        bytes.extend([yes, no]);
        bytes.extend(value.to_ne_bytes());
    }
    Some(bytes)
}

#[cfg(all(test, any(target_arch = "x86_64", target_arch = "aarch64")))]
mod tests {
    use super::*;

    /// What the kernel does with the program, for one call.
    fn run(program: &[u8], architecture: u32, call: u32) -> u32 {
        let (mut at, mut value) = (0, 0);
        loop {
            let i = &program[at * 8..at * 8 + 8];
            let k = u32::from_ne_bytes([i[4], i[5], i[6], i[7]]);
            let jump = |yes: bool| usize::from(if yes { i[2] } else { i[3] });
            at += 1;
            match u16::from_ne_bytes([i[0], i[1]]) {
                LOAD if k == ARCHITECTURE => value = architecture,
                LOAD => value = call,
                IF_EQUAL => at += jump(value == k),
                IF_AT_LEAST => at += jump(value >= k),
                RETURN => return k,
                other => panic!("{other}"),
            }
        }
    }

    #[test]
    fn only_the_listed_calls_of_this_architecture_are_refused() {
        let program = program().unwrap();
        let (own, refused) = CALLS.unwrap();
        for call in 0..600 {
            let expected = match refused.contains(&call) {
                true => NOT_IMPLEMENTED,
                false => ALLOW,
            };
            assert_eq!(run(&program, own, call), expected, "{call}");
        }
        assert_eq!(run(&program, own, X32), NOT_IMPLEMENTED);
        assert_eq!(run(&program, own, X32 | refused[0]), NOT_IMPLEMENTED);
        // i386
        assert_eq!(run(&program, 0x4000_0003, 1), NOT_IMPLEMENTED);
    }
}
