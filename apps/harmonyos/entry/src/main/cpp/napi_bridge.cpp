// Thin C++ N-API bridge statically linking Rust `libagent_ffi.a`.
//
// Invariants (ADR-0001):
// - Zero heavy initialization in module registration (`Init`).
// - `AgentEventCb` copies UTF-8 JSON bytes before calling `napi_call_threadsafe_function`.
// - Teardown always runs `agent_destroy(engine)` BEFORE `napi_release_threadsafe_function`.

#include <atomic>
#include <cstdint>
#include <cstring>
#include <string>

#include <hilog/log.h>
#include <napi/native_api.h>

#include "agent_ffi.h"

#undef LOG_DOMAIN
#undef LOG_TAG
#define LOG_DOMAIN 0xD001
#define LOG_TAG "MobileAgentNapi"

namespace {

struct EngineHolder {
    std::atomic<AgentEngine*> engine{nullptr};
    napi_threadsafe_function tsfn{nullptr};
    napi_env env{nullptr};
    std::atomic<bool> destroyed{false};
};

void CallJsEventCallback(napi_env env, napi_value js_cb, void* /*context*/, void* data) {
    auto* payload = static_cast<std::string*>(data);
    if (payload == nullptr) {
        return;
    }
    if (env == nullptr || js_cb == nullptr) {
        delete payload;
        return;
    }

    napi_value js_str = nullptr;
    napi_status st = napi_create_string_utf8(env, payload->data(), payload->size(), &js_str);
    delete payload;
    if (st != napi_ok || js_str == nullptr) {
        return;
    }

    napi_value undefined = nullptr;
    napi_get_undefined(env, &undefined);
    napi_value result = nullptr;
    st = napi_call_function(env, undefined, js_cb, 1, &js_str, &result);
    if (st != napi_ok) {
        OH_LOG_ERROR(LOG_APP, "failed to invoke ArkTS event callback: status=%{public}d", st);
    }
}

extern "C" void OnRustEvent(void* user_data, const uint8_t* ptr, size_t len) {
    auto* holder = static_cast<EngineHolder*>(user_data);
    if (holder == nullptr || holder->tsfn == nullptr || ptr == nullptr || len == 0) {
        return;
    }
    if (holder->destroyed.load(std::memory_order_acquire)) {
        return;
    }

    // Copy immediately because `ptr` is valid only for this synchronous call.
    auto* copy = new std::string(reinterpret_cast<const char*>(ptr), len);
    napi_status st = napi_call_threadsafe_function(holder->tsfn, copy, napi_tsfn_nonblocking);
    if (st != napi_ok) {
        delete copy;
    }
}

void TeardownHolder(EngineHolder* holder) {
    if (holder == nullptr) {
        return;
    }
    bool expected = false;
    if (!holder->destroyed.compare_exchange_strong(expected, true, std::memory_order_acq_rel)) {
        return;
    }

    // Mandatory order: destroy Rust engine first so no worker thread calls OnRustEvent again.
    AgentEngine* engine = holder->engine.exchange(nullptr, std::memory_order_acq_rel);
    if (engine != nullptr) {
        agent_destroy(engine);
    }

    if (holder->tsfn != nullptr) {
        napi_release_threadsafe_function(holder->tsfn, napi_tsfn_abort);
        holder->tsfn = nullptr;
    }
}

void OnEnvCleanup(void* arg) {
    TeardownHolder(static_cast<EngineHolder*>(arg));
}

void FinalizeHolder(napi_env env, void* finalize_data, void* /*finalize_hint*/) {
    auto* holder = static_cast<EngineHolder*>(finalize_data);
    if (holder == nullptr) {
        return;
    }
    if (env != nullptr) {
        napi_remove_env_cleanup_hook(env, OnEnvCleanup, holder);
    }
    TeardownHolder(holder);
    delete holder;
}

bool ReadUtf8String(napi_env env, napi_value value, std::string* out) {
    size_t len = 0;
    if (napi_get_value_string_utf8(env, value, nullptr, 0, &len) != napi_ok) {
        return false;
    }
    out->resize(len);
    size_t written = 0;
    if (len > 0 && napi_get_value_string_utf8(env, value, out->data(), len + 1, &written) != napi_ok) {
        return false;
    }
    out->resize(written);
    return true;
}

EngineHolder* UnwrapHolder(napi_env env, napi_value handle_obj) {
    void* raw = nullptr;
    if (napi_unwrap(env, handle_obj, &raw) != napi_ok) {
        return nullptr;
    }
    return static_cast<EngineHolder*>(raw);
}

napi_value CreateEngine(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = {nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc < 2) {
        napi_throw_error(env, "INVALID_ARG", "createEngine expects (configJson, onEvent)");
        return nullptr;
    }

    std::string config_json;
    if (!ReadUtf8String(env, args[0], &config_json)) {
        napi_throw_type_error(env, "INVALID_ARG", "configJson must be a UTF-8 string");
        return nullptr;
    }

    napi_valuetype cb_type = napi_undefined;
    if (napi_typeof(env, args[1], &cb_type) != napi_ok || cb_type != napi_function) {
        napi_throw_type_error(env, "INVALID_ARG", "onEvent must be a function");
        return nullptr;
    }

    auto* holder = new EngineHolder();
    holder->env = env;

    napi_value resource_name = nullptr;
    napi_create_string_utf8(env, "mobileagent_event", NAPI_AUTO_LENGTH, &resource_name);
    napi_status st = napi_create_threadsafe_function(
        env,
        args[1],
        nullptr,
        resource_name,
        0,
        1,
        nullptr,
        nullptr,
        nullptr,
        CallJsEventCallback,
        &holder->tsfn
    );
    if (st != napi_ok || holder->tsfn == nullptr) {
        delete holder;
        napi_throw_error(env, "TSFN_CREATE_FAILED", "failed to create threadsafe function");
        return nullptr;
    }

    AgentEngine* engine = agent_create(config_json.c_str(), OnRustEvent, holder);
    if (engine == nullptr) {
        napi_release_threadsafe_function(holder->tsfn, napi_tsfn_abort);
        delete holder;
        napi_throw_error(env, "ENGINE_CREATE_FAILED", "agent_create returned null");
        return nullptr;
    }
    holder->engine.store(engine, std::memory_order_release);

    napi_value handle_obj = nullptr;
    if (napi_create_object(env, &handle_obj) != napi_ok) {
        TeardownHolder(holder);
        delete holder;
        napi_throw_error(env, "HANDLE_CREATE_FAILED", "failed to allocate engine handle");
        return nullptr;
    }

    st = napi_wrap(env, handle_obj, holder, FinalizeHolder, nullptr, nullptr);
    if (st != napi_ok) {
        TeardownHolder(holder);
        delete holder;
        napi_throw_error(env, "WRAP_FAILED", "failed to wrap engine handle");
        return nullptr;
    }

    napi_add_env_cleanup_hook(env, OnEnvCleanup, holder);
    return handle_obj;
}

napi_value DestroyEngine(napi_env env, napi_callback_info info) {
    size_t argc = 1;
    napi_value args[1] = {nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc < 1) {
        napi_throw_error(env, "INVALID_ARG", "destroyEngine expects (handle)");
        return nullptr;
    }

    EngineHolder* holder = UnwrapHolder(env, args[0]);
    if (holder != nullptr) {
        TeardownHolder(holder);
    }

    napi_value undefined = nullptr;
    napi_get_undefined(env, &undefined);
    return undefined;
}

napi_value Dispatch(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = {nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc < 2) {
        napi_throw_error(env, "INVALID_ARG", "dispatch expects (handle, cmdJson)");
        return nullptr;
    }

    EngineHolder* holder = UnwrapHolder(env, args[0]);
    if (holder == nullptr) {
        napi_throw_type_error(env, "INVALID_HANDLE", "invalid engine handle");
        return nullptr;
    }
    AgentEngine* engine = holder->engine.load(std::memory_order_acquire);
    if (engine == nullptr || holder->destroyed.load(std::memory_order_acquire)) {
        napi_throw_error(env, "ENGINE_CLOSED", "engine already destroyed");
        return nullptr;
    }

    std::string cmd_json;
    if (!ReadUtf8String(env, args[1], &cmd_json)) {
        napi_throw_type_error(env, "INVALID_ARG", "cmdJson must be a UTF-8 string");
        return nullptr;
    }

    int32_t rc = agent_dispatch(
        engine,
        reinterpret_cast<const uint8_t*>(cmd_json.data()),
        cmd_json.size()
    );
    napi_value js_rc = nullptr;
    napi_create_int32(env, rc, &js_rc);
    return js_rc;
}

napi_value Query(napi_env env, napi_callback_info info) {
    size_t argc = 2;
    napi_value args[2] = {nullptr, nullptr};
    napi_get_cb_info(env, info, &argc, args, nullptr, nullptr);
    if (argc < 2) {
        napi_throw_error(env, "INVALID_ARG", "query expects (handle, reqJson)");
        return nullptr;
    }

    EngineHolder* holder = UnwrapHolder(env, args[0]);
    if (holder == nullptr) {
        napi_throw_type_error(env, "INVALID_HANDLE", "invalid engine handle");
        return nullptr;
    }
    AgentEngine* engine = holder->engine.load(std::memory_order_acquire);
    if (engine == nullptr || holder->destroyed.load(std::memory_order_acquire)) {
        napi_throw_error(env, "ENGINE_CLOSED", "engine already destroyed");
        return nullptr;
    }

    std::string req_json;
    if (!ReadUtf8String(env, args[1], &req_json)) {
        napi_throw_type_error(env, "INVALID_ARG", "reqJson must be a UTF-8 string");
        return nullptr;
    }

    AgentBytes res = agent_query(
        engine,
        reinterpret_cast<const uint8_t*>(req_json.data()),
        req_json.size()
    );

    napi_value js_out = nullptr;
    if (res.ptr != nullptr && res.len > 0) {
        napi_create_string_utf8(env, reinterpret_cast<const char*>(res.ptr), res.len, &js_out);
    } else {
        napi_create_string_utf8(env, "", 0, &js_out);
    }
    agent_bytes_free(res);
    return js_out;
}

napi_value Init(napi_env env, napi_value exports) {
    // Only register method descriptors here; never perform runtime or IO init during dlopen.
    napi_property_descriptor desc[] = {
        {"createEngine", nullptr, CreateEngine, nullptr, nullptr, nullptr, napi_default, nullptr},
        {"destroyEngine", nullptr, DestroyEngine, nullptr, nullptr, nullptr, napi_default, nullptr},
        {"dispatch", nullptr, Dispatch, nullptr, nullptr, nullptr, napi_default, nullptr},
        {"query", nullptr, Query, nullptr, nullptr, nullptr, napi_default, nullptr},
    };
    napi_define_properties(env, exports, sizeof(desc) / sizeof(desc[0]), desc);
    return exports;
}

napi_module g_mobileagent_module = {
    .nm_version = 1,
    .nm_flags = 0,
    .nm_filename = nullptr,
    .nm_register_func = Init,
    .nm_modname = "mobileagent_napi",
    .nm_priv = nullptr,
    .reserved = {0},
};

} // namespace

extern "C" __attribute__((constructor)) void RegisterMobileAgentNapiModule(void) {
    napi_module_register(&g_mobileagent_module);
}
