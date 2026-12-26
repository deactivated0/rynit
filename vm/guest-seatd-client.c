#include <libseat.h>
#include <stdio.h>
#include <unistd.h>

static void enable(struct libseat *seat, void *context)
{
    (void)seat;
    (void)context;
}

static void disable(struct libseat *seat, void *context)
{
    (void)context;
    libseat_disable_seat(seat);
}

int main(void)
{
    const struct libseat_seat_listener listener = {
        .enable_seat = enable,
        .disable_seat = disable,
    };
    if (geteuid() == 0)
        return 2;
    struct libseat *seat = libseat_open_seat(&listener, NULL);
    if (!seat)
        return 1;
    printf("uid=%lu seat=%s\n", (unsigned long)geteuid(), libseat_seat_name(seat));
    return libseat_close_seat(seat) == 0 ? 0 : 2;
}
