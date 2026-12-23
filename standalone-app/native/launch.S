// launch PARENT_PID PROGRAM ARGS...: ask for SIGTERM when the parent dies, check that it is still PARENT_PID, then
// become PROGRAM. The kernel ends the backend with the app this way, however the app ends. No libc, as an app may only
// execute files of its APK, and this one has to run before glibc's loader. An error exits with 126.
.text
.globl _start
.type _start, %function
_start:
    mov x0, #1
    mov x1, #15
    mov x2, #0
    mov x3, #0
    mov x4, #0
    mov x8, #167            // prctl(PR_SET_PDEATHSIG, SIGTERM)
    svc #0
    cbnz x0, fail

    mov x8, #173            // getppid()
    svc #0
    ldr x1, [sp, #16]       // argv[1], as a decimal number in x2
    mov x2, #0
    mov x4, #10
read_pid:
    ldrb w3, [x1], #1
    cbz w3, compare_pid
    sub w3, w3, #48
    madd x2, x2, x4, x3
    b read_pid
compare_pid:
    cmp x0, x2
    b.ne fail

    ldr x3, [sp]            // argc
    add x1, sp, #24         // &argv[2]
    add x2, sp, #16
    add x2, x2, x3, lsl #3  // &argv[argc + 1], the environment
    ldr x0, [x1]
    mov x8, #221            // execve(argv[2], &argv[2], environment)
    svc #0
fail:
    mov x0, #126
    mov x8, #93             // exit(126)
    svc #0
.size _start, .-_start
.section .note.GNU-stack,"",%progbits
