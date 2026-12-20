// qingluo keychain helper.
//
// The desktop app is rebuilt frequently, and every rebuild changes its code
// directory hash (cdhash). macOS keychain items remember the partition identity
// (cdhash for locally signed apps without a Team ID) of the process that
// created them, so storing API keys directly from the app forces the user to
// re-authorize the keychain after every rebuild.
//
// This tiny helper is compiled once, signed with the stable local certificate,
// and installed outside the .app bundle (Application Support). It is the only
// process trusted by the item ACL / partition list, and its own identity never
// changes when the desktop app is rebuilt. The app talks to it over stdin/stdout
// so secrets never appear in argv or environment variables.

#include <Security/Security.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#ifndef HELPER_VERSION
#define HELPER_VERSION "dev"
#endif

static int read_all_stdin(unsigned char **out, size_t *outlen) {
    size_t cap = 4096, len = 0;
    unsigned char *buf = malloc(cap);
    if (!buf) return -1;
    for (;;) {
        if (len == cap) {
            cap *= 2;
            unsigned char *nb = realloc(buf, cap);
            if (!nb) { free(buf); return -1; }
            buf = nb;
        }
        size_t n = fread(buf + len, 1, cap - len, stdin);
        len += n;
        if (n == 0) {
            if (ferror(stdin)) { free(buf); return -1; }
            break;
        }
    }
    if (len > 0 && buf[len - 1] == '\n') len--;
    if (len > 0 && buf[len - 1] == '\r') len--;
    *out = buf;
    *outlen = len;
    return 0;
}

int main(int argc, char **argv) {
    if (argc >= 2 && strcmp(argv[1], "version") == 0) {
        printf("%s\n", HELPER_VERSION);
        return 0;
    }
    if (argc < 4) {
        fprintf(stderr, "usage: qingluo-keychain-helper version | get|set|delete|exists <service> <account>\n");
        return 2;
    }
    const char *op = argv[1];
    const char *service = argv[2];
    const char *account = argv[3];
    UInt32 service_len = (UInt32)strlen(service);
    UInt32 account_len = (UInt32)strlen(account);

    if (strcmp(op, "get") == 0) {
        UInt32 len = 0;
        void *data = NULL;
        SecKeychainItemRef item = NULL;
        OSStatus st = SecKeychainFindGenericPassword(NULL, service_len, service, account_len, account, &len, &data, &item);
        if (st != noErr) return st == errSecItemNotFound ? 44 : 1;
        if (len > 0) fwrite(data, 1, len, stdout);
        SecKeychainItemFreeContent(NULL, data);
        if (item) CFRelease(item);
        return 0;
    }

    if (strcmp(op, "exists") == 0) {
        SecKeychainItemRef item = NULL;
        OSStatus st = SecKeychainFindGenericPassword(NULL, service_len, service, account_len, account, NULL, NULL, &item);
        if (st == noErr) { if (item) CFRelease(item); return 0; }
        return st == errSecItemNotFound ? 44 : 1;
    }

    if (strcmp(op, "set") == 0) {
        unsigned char *secret = NULL;
        size_t len = 0;
        if (read_all_stdin(&secret, &len) != 0) return 1;
        SecKeychainItemRef item = NULL;
        OSStatus st = SecKeychainFindGenericPassword(NULL, service_len, service, account_len, account, NULL, NULL, &item);
        if (st == noErr) {
            st = SecKeychainItemModifyAttributesAndData(item, NULL, (UInt32)len, secret);
            CFRelease(item);
        } else if (st == errSecItemNotFound) {
            st = SecKeychainAddGenericPassword(NULL, service_len, service, account_len, account, (UInt32)len, secret, &item);
            if (item) CFRelease(item);
        }
        memset(secret, 0, len);
        free(secret);
        if (st != noErr) {
            fprintf(stderr, "keychain set failed: %d\n", (int)st);
            return 1;
        }
        return 0;
    }

    if (strcmp(op, "delete") == 0) {
        SecKeychainItemRef item = NULL;
        OSStatus st = SecKeychainFindGenericPassword(NULL, service_len, service, account_len, account, NULL, NULL, &item);
        if (st == errSecItemNotFound) return 0;
        if (st != noErr) return 1;
        st = SecKeychainItemDelete(item);
        CFRelease(item);
        if (st == errSecItemNotFound) return 0;
        if (st != noErr) {
            fprintf(stderr, "keychain delete failed: %d\n", (int)st);
            return 1;
        }
        return 0;
    }

    fprintf(stderr, "unknown operation: %s\n", op);
    return 2;
}
