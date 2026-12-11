// Starts Chromium's sandbox in a helper process, before any other code runs.
//
// The helper links this library first and the CEF framework after it. dyld maps both,
// then runs their initializers in link order, so the constructor below applies the
// sandbox before an initializer in the framework, in AppKit or in any other library
// but libSystem. Chrome does the same with its libaperitif. That lets the helper link
// the framework at launch, which saves 12.5 MB in every process (ADR 0042), and still
// be sandboxed (ADR 0075).
//
// Whatever runs here runs with the human's full rights, and whatever it opens stays
// open to a page that takes over the process. So: plain C, no dependency but
// libSystem and CEF's own sandbox library, and nothing that is not needed.

#include <crt_externs.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/types.h>
#include <unistd.h>

// From CEF's libcef_sandbox.dylib. Reads the policy the browser process sends over the
// pipe named in --seatbelt-client and applies it. Does nothing, and succeeds, without
// that switch. NULL means it failed.
void *cef_sandbox_initialize(int argc, char **argv);

// From libSystem, in no public header. 1 if the process is sandboxed.
int sandbox_check(pid_t pid, const char *operation, int type, ...);

// From libSystem, in no public header. Reads a process's code signing flags.
int csops(pid_t pid, unsigned int ops, void *data, size_t size);
#define CS_OPS_STATUS 0
#define CS_RUNTIME 0x00010000

// The exit status of a process that would have run without its sandbox. EX_CONFIG.
#define REFUSED 78

static bool started = false;

// Ends the process without a crash report, which could put a dialog on the human's
// screen for every try. Chromium sees the process end and logs it.
__attribute__((noreturn)) static void refuse(const char *why) {
  fprintf(stderr, "tandem sandbox: %s. This process stops here.\n", why);
  _exit(REFUSED);
}

// Whether the process is signed with the hardened runtime, as every release is and no
// dev build is. An unreadable signature counts as a release.
static bool hardened(void) {
  uint32_t flags = 0;
  return csops(getpid(), CS_OPS_STATUS, &flags, sizeof(flags)) != 0 ||
         (flags & CS_RUNTIME) != 0;
}

__attribute__((constructor)) static void start(void) {
  const int argc = *_NSGetArgc();
  char **argv = *_NSGetArgv();

  bool has_policy = false;
  bool no_sandbox = false;
  bool utility = false;
  bool type_none = false;
  for (int i = 1; i < argc; i++) {
    if (strncmp(argv[i], "--seatbelt-client=", strlen("--seatbelt-client=")) == 0) {
      has_policy = true;
    } else if (strcmp(argv[i], "--no-sandbox") == 0) {
      no_sandbox = true;
    } else if (strcmp(argv[i], "--service-sandbox-type=none") == 0) {
      type_none = true;
    } else if (strcmp(argv[i], "--type=utility") == 0) {
      utility = true;
    }
  }

  if (has_policy) {
    // Kept for the life of the process. Destroying it would not lift the sandbox.
    if (cef_sandbox_initialize(argc, argv) == NULL) {
      refuse("the sandbox did not start");
    }
    if (sandbox_check(getpid(), NULL, 0) != 1) {
      refuse("the sandbox started but macOS says it is not on");
    }
  } else if (no_sandbox) {
    if (hardened()) {
      refuse("--no-sandbox has no place in a release");
    }
  } else if (!(utility && type_none)) {
    // Chromium runs a few services without a sandbox, by name, such as the camera's.
    // Anything else must come with a policy.
    refuse("no sandbox policy was given");
  }
  started = true;
}

// Called from the helper's main. It makes the linker keep this library, and stops the
// process if the constructor did not run to its end.
__attribute__((visibility("default"))) void tandem_sandbox_check(void) {
  if (!started) {
    refuse("the sandbox library did not run");
  }
}
