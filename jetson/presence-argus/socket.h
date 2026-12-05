/* Client side of argus.sock. Plain C. The daemon binds; this connects. */
#ifndef PRESENCE_ARGUS_SOCKET_H
#define PRESENCE_ARGUS_SOCKET_H

#include "wire.h"

/* PRESENCE_ARGUS_SOCKET, else the sibling argus.sock of PRESENCE_DAEMON_SOCKET,
   else $XDG_RUNTIME_DIR/pachakutech/argus.sock, else /tmp/pachakutech/argus.sock. */
int argus_resolve_path(char *out, size_t out_len);

int argus_connect_path(const char *path);

/* 0 sent, -1 error. fds may be null when nfds is 0. Blocking send. */
int argus_send_datagram(int fd, const uint8_t *bytes, const int *fds, int nfds);

/* 1 datagram, 0 EAGAIN, -1 closed or error.
   Unexpected rights are returned in fds so the caller can close them. */
int argus_recv_datagram(int fd, uint8_t out[ARGUS_DATAGRAM_LEN], int *fds, int max_fds, int *nfds);

#endif
