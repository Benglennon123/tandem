// Tries, from inside each helper process, what its sandbox must refuse.
//
// scripts/check/sandbox-check.py loads this into an ad hoc build with
// DYLD_INSERT_LIBRARIES. It opens its report before the sandbox starts, waits for the
// sandbox, then tries. Where there is none it tries after two seconds all the same, so
// a build without a sandbox shows up as one that can do everything. A release ignores
// DYLD_INSERT_LIBRARIES, so there the check only asks the kernel from outside.

#include <arpa/inet.h>
#include <crt_externs.h>
#include <errno.h>
#include <fcntl.h>
#include <pthread.h>
#include <spawn.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

int sandbox_check(pid_t pid, const char *operation, int type, ...);

static int report = -1;
static char canary[1024];
static char made[1024];
static int port;

static void say(const char *what, int failed) {
  dprintf(report, "%d %s %s\n", getpid(), what, failed ? strerror(failed) : "done");
}

static void *attempt(void *unused) {
  (void)unused;
  for (int i = 0; i < 200 && sandbox_check(getpid(), NULL, 0) != 1; i++) {
    usleep(10000);
  }

  char byte;
  int fd = open(canary, O_RDONLY);
  say("read", fd < 0 || read(fd, &byte, 1) != 1 ? errno : 0);

  fd = open(made, O_WRONLY | O_CREAT, 0600);
  say("write", fd < 0 ? errno : 0);

  struct sockaddr_in to = {.sin_family = AF_INET, .sin_port = htons((uint16_t)port)};
  inet_pton(AF_INET, "127.0.0.1", &to.sin_addr);
  fd = socket(AF_INET, SOCK_STREAM, 0);
  say("connect", fd < 0 || connect(fd, (struct sockaddr *)&to, sizeof(to)) != 0 ? errno : 0);

  pid_t child = 0;
  char *const argv[] = {"/usr/bin/true", NULL};
  char *const env[] = {NULL};
  say("spawn", posix_spawn(&child, argv[0], NULL, NULL, argv, env));
  return NULL;
}

__attribute__((constructor)) static void load(void) {
  // Only helpers: the browser process has no --type, and is never sandboxed.
  int helper = 0;
  for (int i = 1; i < *_NSGetArgc(); i++) {
    helper |= strncmp((*_NSGetArgv())[i], "--type=", 7) == 0;
  }
  const char *dir = getenv("SANDBOX_PROBE_DIR");
  const char *to_port = getenv("SANDBOX_PROBE_PORT");
  if (!helper || !dir || !to_port) {
    return;
  }
  port = atoi(to_port);
  char path[1024];
  snprintf(path, sizeof(path), "%s/report", dir);
  snprintf(canary, sizeof(canary), "%s/canary", dir);
  snprintf(made, sizeof(made), "%s/made-%d", dir, getpid());
  report = open(path, O_WRONLY | O_APPEND);
  pthread_t thread;
  if (report >= 0 && pthread_create(&thread, NULL, attempt, NULL) == 0) {
    pthread_detach(thread);
  }
}
