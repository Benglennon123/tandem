// Test only. scripts/check/gpu-hang-check.py inserts this into a dev bundle. It hangs
// the compositor thread of the first GPU process, as a driver or a deadlock would.
#include <crt_externs.h>
#include <fcntl.h>
#include <mach/mach.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static thread_act_t find(const char *name) {
  thread_act_array_t threads;
  mach_msg_type_number_t count;
  if (task_threads(mach_task_self(), &threads, &count) != KERN_SUCCESS) return 0;
  for (unsigned i = 0; i < count; i++) {
    char got[64] = {0};
    pthread_t thread = pthread_from_mach_thread_np(threads[i]);
    if (thread && !pthread_getname_np(thread, got, sizeof got) && !strcmp(got, name)) {
      return threads[i];
    }
  }
  return 0;
}

static void *hang(void *unused) {
  (void)unused;
  sleep((unsigned)atoi(getenv("GPU_HANG_AFTER")));
  thread_act_t thread = find("VizCompositorThread");
  int hung = thread && thread_suspend(thread) == KERN_SUCCESS;
  fprintf(stderr, "gpu-hang: %s pid=%d\n", hung ? "hung" : "no compositor thread", getpid());
  return NULL;
}

__attribute__((constructor)) static void start(void) {
  int gpu = 0;
  for (int i = 1; i < *_NSGetArgc(); i++) gpu |= !strcmp((*_NSGetArgv())[i], "--type=gpu-process");
  const char *once = getenv("GPU_HANG_ONCE");
  if (!gpu || !once || !getenv("GPU_HANG_AFTER")) return;
  // The process that takes over must run clean. This is before the sandbox starts.
  if (open(once, O_CREAT | O_EXCL | O_WRONLY, 0600) < 0) return;
  pthread_t thread;
  pthread_create(&thread, NULL, hang, NULL);
}
