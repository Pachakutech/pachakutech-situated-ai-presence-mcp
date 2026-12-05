#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif

#include "socket.h"

#include <errno.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <unistd.h>

int argus_resolve_path(char *out, size_t out_len) {
    const char *over;
    const char *presence;
    const char *xdg;
    const char *slash;
    size_t dir_len;
    if (!out || out_len < 16) {
        return -1;
    }
    over = getenv("PRESENCE_ARGUS_SOCKET");
    if (over && *over) {
        if (strlen(over) + 1 > out_len) {
            return -1;
        }
        memcpy(out, over, strlen(over) + 1);
        return 0;
    }
    presence = getenv("PRESENCE_DAEMON_SOCKET");
    if (presence && *presence && (slash = strrchr(presence, '/')) != 0) {
        dir_len = (size_t)(slash - presence);
        if (dir_len + 1 + sizeof("argus.sock") <= out_len) {
            memcpy(out, presence, dir_len + 1);
            memcpy(out + dir_len + 1, "argus.sock", sizeof("argus.sock"));
            return 0;
        }
    }
    xdg = getenv("XDG_RUNTIME_DIR");
    if (xdg && *xdg) {
        if (strlen(xdg) + sizeof("/pachakutech/argus.sock") > out_len) {
            return -1;
        }
        memcpy(out, xdg, strlen(xdg));
        memcpy(out + strlen(xdg), "/pachakutech/argus.sock", sizeof("/pachakutech/argus.sock"));
        return 0;
    }
    if (sizeof("/tmp/pachakutech/argus.sock") > out_len) {
        return -1;
    }
    memcpy(out, "/tmp/pachakutech/argus.sock", sizeof("/tmp/pachakutech/argus.sock"));
    return 0;
}

int argus_connect_path(const char *path) {
    struct sockaddr_un addr;
    int fd;
    size_t len;
    if (!path) {
        return -1;
    }
    len = strlen(path);
    if (len == 0 || len + 1 > sizeof(addr.sun_path)) {
        return -1;
    }
    fd = socket(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0);
    if (fd < 0) {
        return -1;
    }
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    memcpy(addr.sun_path, path, len + 1);
    if (connect(fd, (struct sockaddr *)&addr, (socklen_t)(offsetof(struct sockaddr_un, sun_path) + len + 1)) < 0) {
        close(fd);
        return -1;
    }
    return fd;
}

int argus_send_datagram(int fd, const uint8_t *bytes, const int *fds, int nfds) {
    struct iovec iov;
    struct msghdr msg;
    char control[CMSG_SPACE(sizeof(int) * 8)];
    struct cmsghdr *cmsg;
    ssize_t n;
    if (!bytes || nfds < 0 || nfds > 8 || (nfds > 0 && !fds)) {
        return -1;
    }
    memset(&msg, 0, sizeof(msg));
    iov.iov_base = (void *)bytes;
    iov.iov_len = ARGUS_DATAGRAM_LEN;
    msg.msg_iov = &iov;
    msg.msg_iovlen = 1;
    if (nfds > 0) {
        msg.msg_control = control;
        msg.msg_controllen = CMSG_SPACE(sizeof(int) * (size_t)nfds);
        cmsg = CMSG_FIRSTHDR(&msg);
        cmsg->cmsg_level = SOL_SOCKET;
        cmsg->cmsg_type = SCM_RIGHTS;
        cmsg->cmsg_len = CMSG_LEN(sizeof(int) * (size_t)nfds);
        memcpy(CMSG_DATA(cmsg), fds, sizeof(int) * (size_t)nfds);
    }
    n = sendmsg(fd, &msg, MSG_NOSIGNAL);
    if (n < 0 || (size_t)n != ARGUS_DATAGRAM_LEN) {
        return -1;
    }
    return 0;
}

int argus_recv_datagram(int fd, uint8_t out[ARGUS_DATAGRAM_LEN], int *fds, int max_fds, int *nfds) {
    struct iovec iov;
    struct msghdr msg;
    char control[CMSG_SPACE(sizeof(int) * 8)];
    struct cmsghdr *cmsg;
    ssize_t n;
    int got = 0;
    if (nfds) {
        *nfds = 0;
    }
    if (!out) {
        return -1;
    }
    memset(&msg, 0, sizeof(msg));
    iov.iov_base = out;
    iov.iov_len = ARGUS_DATAGRAM_LEN;
    msg.msg_iov = &iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control;
    msg.msg_controllen = sizeof(control);
    n = recvmsg(fd, &msg, MSG_DONTWAIT | MSG_NOSIGNAL);
    if (n < 0) {
        if (errno == EAGAIN || errno == EWOULDBLOCK) {
            return 0;
        }
        return -1;
    }
    if (n == 0 || (size_t)n != ARGUS_DATAGRAM_LEN || (msg.msg_flags & MSG_CTRUNC)) {
        return -1;
    }
    for (cmsg = CMSG_FIRSTHDR(&msg); cmsg; cmsg = CMSG_NXTHDR(&msg, cmsg)) {
        int count;
        int i;
        if (cmsg->cmsg_level != SOL_SOCKET || cmsg->cmsg_type != SCM_RIGHTS) {
            continue;
        }
        count = (int)((cmsg->cmsg_len - CMSG_LEN(0)) / sizeof(int));
        for (i = 0; i < count; i++) {
            int raw;
            memcpy(&raw, CMSG_DATA(cmsg) + i * sizeof(int), sizeof(raw));
            if (fds && got < max_fds) {
                fds[got++] = raw;
            } else if (raw >= 0) {
                close(raw);
            }
        }
    }
    if (nfds) {
        *nfds = got;
    }
    return 1;
}
