#ifndef MOBILEAGENT_AGENT_FFI_H
#define MOBILEAGENT_AGENT_FFI_H

#pragma once

#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>

#define AGENT_OK 0

#define AGENT_ERR_NULL_PTR 1

#define AGENT_ERR_INVALID_UTF8 2

#define AGENT_ERR_INVALID_PAYLOAD 3

#define AGENT_ERR_CLOSED 4

#define AGENT_ERR_PANIC -1

/**
 * Opaque handle representing a single isolated agent engine instance.
 */
typedef struct AgentEngine AgentEngine;

/**
 * Callback invoked from Rust worker threads to push UTF-8 JSON events to the host.
 *
 * The `ptr` buffer is valid only during the synchronous invocation.
 */
typedef void (*AgentEventCb)(void *user_data, const uint8_t *ptr, size_t len);

/**
 * Owned byte buffer returned by `agent_query`. Must be released with `agent_bytes_free`.
 */
typedef struct AgentBytes {
    uint8_t *ptr;
    size_t len;
    size_t cap;
} AgentBytes;

#ifdef __cplusplus
extern "C" {
#endif // __cplusplus

/**
 * Creates a new `AgentEngine` instance from a null-terminated UTF-8 JSON `InitConfig`.
 * Returns `NULL` on invalid input, runtime failure, or panic.
 */
struct AgentEngine *agent_create(const char *init_config_json, AgentEventCb cb, void *user_data);

/**
 * Stops callbacks, shuts down the Tokio runtime, and frees `engine`.
 * Passing `NULL` is a safe no-op.
 */
void agent_destroy(struct AgentEngine *engine);

/**
 * Dispatches an asynchronous UTF-8 JSON `Command` to `engine`.
 * Returns `0` (`AGENT_OK`) if accepted; non-zero on error.
 */
int32_t agent_dispatch(struct AgentEngine *engine, const uint8_t *cmd_ptr, size_t cmd_len);

/**
 * Executes a lightweight synchronous UTF-8 JSON `Query` and returns owned JSON bytes.
 * Caller must release the returned buffer with `agent_bytes_free`.
 */
struct AgentBytes agent_query(struct AgentEngine *engine, const uint8_t *req_ptr, size_t req_len);

/**
 * Frees a byte buffer previously returned by `agent_query`.
 */
void agent_bytes_free(struct AgentBytes bytes);

#ifdef __cplusplus
}  // extern "C"
#endif  // __cplusplus

#endif  /* MOBILEAGENT_AGENT_FFI_H */
