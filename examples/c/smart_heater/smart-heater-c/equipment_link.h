/* Talks to Building Simulator over the equipment link, version 1.
 *
 * docs/equipment-link.md describes the messages. You can use this file for other equipment
 * without a change. It needs a C99 compiler and no other libraries. Include it in one .c file.
 *
 * Call link_run(step, reset) from main. It answers the simulator until that says stop.
 *   step(t) is called in every round with the simulated time in seconds. In it,
 *     link_sensor("id") is what a sensor measures, by its id in equipment.json, and
 *     link_command("id", value) is the command for an actuator, in %.
 *   reset() is called when the equipment starts anew.
 */

#ifndef EQUIPMENT_LINK_H
#define EQUIPMENT_LINK_H

#ifdef _MSC_VER
#define _CRT_SECURE_NO_WARNINGS /* It warns about getenv, which is standard C. */
#endif

#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifdef _WIN32
#include <winsock2.h>
#ifdef _MSC_VER
#pragma comment(lib, "ws2_32.lib")
#endif
typedef SOCKET link_socket;
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <netinet/tcp.h>
#include <sys/socket.h>
#include <unistd.h>
typedef int link_socket;
#define INVALID_SOCKET (-1)
#endif

/* The longest line, in bytes. The simulator accepts no longer ones either. */
#define LINK_LINE 65536

static link_socket link_connection;
static char link_message[LINK_LINE]; /* The message that is answered now. */
static char link_answer[LINK_LINE];
static size_t link_length; /* Of the answer so far. */
static int link_commands;  /* How many are in it. */

static double clamp(double value, double low, double high)
{
    return value < low ? low : value > high ? high : value;
}

static void link_fail(const char *what, const char *about)
{
    fprintf(stderr, "%s%s\n", what, about);
    exit(1);
}

/* ---- Reading JSON ---- */

static const char *link_after_space(const char *json)
{
    return json + strspn(json, " \t\r\n");
}

/* Where the text that begins at the quote `json` ends. */
static const char *link_after_text(const char *json)
{
    for (json++; *json && *json != '"'; json++)
        if (*json == '\\' && json[1])
            json++;
    return *json ? json + 1 : json;
}

/* Where the value that begins at `json` ends, with all that is in it. */
static const char *link_after_value(const char *json)
{
    int depth = 0;
    while (*json) {
        if (*json == '"') {
            json = link_after_text(json);
        } else if (*json == '{' || *json == '[') {
            depth++;
            json++;
        } else if (*json == '}' || *json == ']') {
            if (depth == 0)
                return json;
            depth--;
            json++;
        } else if (depth == 0 && *json == ',') {
            return json;
        } else {
            json++;
            continue;
        }
        if (depth == 0)
            return json;
    }
    return json;
}

/* The value with this key in the object that begins at `json`, or NULL. */
static const char *link_find(const char *json, const char *key)
{
    size_t length = strlen(key);
    if (!json || *(json = link_after_space(json)) != '{')
        return NULL;
    json = link_after_space(json + 1);
    while (*json == '"') {
        const char *name = json + 1;
        const char *end = link_after_text(json);
        int is_it = (size_t)(end - name) == length + 1 && strncmp(name, key, length) == 0;
        json = link_after_space(end);
        if (*json != ':')
            return NULL;
        json = link_after_space(json + 1);
        if (is_it)
            return json;
        json = link_after_space(link_after_value(json));
        if (*json == ',')
            json = link_after_space(json + 1);
    }
    return NULL;
}

static double link_number(const char *json, const char *name)
{
    char *end = NULL;
    double number = json ? strtod(json, &end) : 0;
    if (!json || end == json)
        link_fail("The simulator sent no number for ", name);
    return number;
}

static int link_is(const char *type)
{
    const char *json = link_find(link_message, "type");
    size_t length = strlen(type);
    return json && *json == '"' && strncmp(json + 1, type, length) == 0 && json[length + 1] == '"';
}

/* ---- Sending and receiving lines ---- */

/* The next line, without its line feed, in `link_message`. 0 when there are no more. */
static int link_receive(void)
{
    static char received[LINK_LINE];
    static size_t from, to;
    size_t length = 0;
    for (;;) {
        while (from < to) {
            char c = received[from++];
            if (c == '\n') {
                link_message[length] = 0;
                return 1;
            }
            if (length + 1 == sizeof link_message)
                link_fail("The simulator sent a line that is too long", "");
            link_message[length++] = c;
        }
        {
            int count = (int)recv(link_connection, received, sizeof received, 0);
            if (count <= 0)
                return 0;
            from = 0;
            to = (size_t)count;
        }
    }
}

static void link_add(const char *text)
{
    size_t length = strlen(text);
    if (link_length + length >= sizeof link_answer)
        link_fail("The answer is too long", "");
    memcpy(link_answer + link_length, text, length + 1);
    link_length += length;
}

/* Sends the answer and a line feed. 0 when the simulator is gone. */
static int link_send(void)
{
    size_t sent = 0;
    link_add("\n");
    while (sent < link_length) {
        int count = (int)send(link_connection, link_answer + sent, (int)(link_length - sent), 0);
        if (count <= 0)
            return 0;
        sent += (size_t)count;
    }
    link_length = 0;
    return 1;
}

static void link_connect(void)
{
    /* The simulator gives its port to a program that it starts. 7021 is the port of the first
     * program that you start yourself, for example from a debugger. */
    const char *port = getenv("BSIM_LINK_PORT");
    struct sockaddr_in address;
    int yes = 1;
#ifdef _WIN32
    WSADATA data;
    if (WSAStartup(MAKEWORD(2, 2), &data) != 0)
        link_fail("Windows has no network", "");
#endif
    if (!port)
        port = "7021";
    memset(&address, 0, sizeof address);
    address.sin_family = AF_INET;
    address.sin_port = htons((unsigned short)atoi(port));
    address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    link_connection = socket(AF_INET, SOCK_STREAM, 0);
    if (link_connection == INVALID_SOCKET ||
        connect(link_connection, (struct sockaddr *)&address, sizeof address) != 0)
        link_fail("No building waits for this program on 127.0.0.1:", port);
    /* Without this, some systems hold short messages back. */
    setsockopt(link_connection, IPPROTO_TCP, TCP_NODELAY, (const char *)&yes, sizeof yes);
#ifdef SO_NOSIGPIPE
    /* macOS would otherwise end the program without a word when the simulator is gone. */
    setsockopt(link_connection, SOL_SOCKET, SO_NOSIGPIPE, &yes, sizeof yes);
#endif
}

/* ---- What a program uses ---- */

static double link_sensor(const char *id)
{
    return link_number(link_find(link_find(link_message, "sensors"), id), id);
}

static void link_command(const char *id, double value)
{
    char number[40];
    snprintf(number, sizeof number, "%.17g", value);
    link_add(link_commands++ ? ",\"" : "\"");
    link_add(id);
    link_add("\":");
    link_add(number);
}

static int link_run(void (*step)(double t), void (*reset)(void))
{
    link_connect();
    /* Each message is one line of JSON, and gets one answer. An error gets none. */
    while (link_receive()) {
        if (link_is("error")) {
            fprintf(stderr, "The simulator did not accept the answer: %s\n", link_message);
            continue;
        }
        if (link_is("hello")) {
            link_add("{\"type\":\"ready\",\"version\":1}");
        } else if (link_is("step")) {
            link_commands = 0;
            link_add("{\"type\":\"commands\",\"actuators\":{");
            step(link_number(link_find(link_message, "time_ms"), "time_ms") / 1000);
            link_add("}}");
        } else {
            if (link_is("reset"))
                reset();
            link_add("{\"type\":\"done\"}");
        }
        if (!link_send() || link_is("stop"))
            break;
    }
    return 0;
}

#endif
