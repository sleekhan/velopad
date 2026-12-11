#import <Foundation/Foundation.h>
#import <Foundation/NSAppleEventDescriptor.h>
#import <Foundation/NSAppleEventManager.h>
#import <dispatch/dispatch.h>
#import <objc/runtime.h>
#import <stdio.h>
#import <string.h>

/* Minimal AppKit declarations (linked from -framework AppKit) to avoid
   Xcode-only module/umbrella header dependencies under osxcross clang. */
@interface NSApplication : NSObject
+ (NSApplication *)sharedApplication;
- (id)delegate;
- (void)setDelegate:(id)delegate;
- (void)activateIgnoringOtherApps:(BOOL)flag;
- (void)setServicesProvider:(id)provider;
- (void)replyToOpenOrPrint:(NSUInteger)reply;
@end

@interface NSWorkspace : NSObject
+ (NSWorkspace *)sharedWorkspace;
- (void)activateFileViewerSelectingURLs:(NSArray<NSURL *> *)fileURLs;
@end

@interface NSPasteboard : NSObject
+ (NSPasteboard *)generalPasteboard;
- (NSInteger)clearContents;
- (BOOL)setData:(NSData *)data forType:(NSString *)dataType;
- (BOOL)setString:(NSString *)string forType:(NSString *)dataType;
- (NSArray *)readObjectsForClasses:(NSArray<Class> *)classArray
                           options:(NSDictionary *)options;
- (id)propertyListForType:(NSString *)dataType;
@end

extern NSString *const NSPasteboardURLReadingFileURLsOnlyKey;
extern NSString *const NSApplicationWillFinishLaunchingNotification;
extern NSString *const NSApplicationDidFinishLaunchingNotification;

/* Standard Apple Event FourCC constants */
enum {
    kVeloPadCoreEventClass = 0x61657674,  /* 'aevt' */
    kVeloPadAEOpenDocuments = 0x6F646F63, /* 'odoc' */
    kVeloPadKeyDirectObject = 0x2D2D2D2D, /* '----' */
    kVeloPadTypeAEList = 0x6C697374,      /* 'list' */
    kVeloPadTypeFileURL = 0x6675726C      /* 'furl' */
};

extern void velopad_on_macos_open_file(const char *path);
extern int velopad_should_terminate(void);

static void velopad_dispatch_path(NSString *path) {
    if (path && [path length] > 0) {
        velopad_on_macos_open_file([path UTF8String]);
    }
}

static void velopad_dispatch_url(NSURL *url) {
    if (url && [url isFileURL]) {
        velopad_dispatch_path([url path]);
    }
}

static void velopad_activate_app(void) {
    dispatch_async(dispatch_get_main_queue(), ^{
        [[NSApplication sharedApplication] activateIgnoringOtherApps:YES];
    });
}

/* ---- Dynamic NSApplicationDelegate methods injected onto winit's delegate ---- */

static void velopad_delegate_open_urls(id self, SEL _cmd, NSApplication *app, NSArray<NSURL *> *urls) {
    (void)self;
    (void)_cmd;
    (void)app;
    for (id obj in urls) {
        if ([obj isKindOfClass:[NSURL class]]) {
            velopad_dispatch_url((NSURL *)obj);
        }
    }
    velopad_activate_app();
}

static void velopad_delegate_open_files(id self, SEL _cmd, NSApplication *app, NSArray<NSString *> *filenames) {
    (void)self;
    (void)_cmd;
    for (id obj in filenames) {
        if ([obj isKindOfClass:[NSString class]]) {
            velopad_dispatch_path((NSString *)obj);
        }
    }
    /* NSApplicationDelegateReplySuccess == 0 */
    [app replyToOpenOrPrint:0];
    velopad_activate_app();
}

static BOOL velopad_delegate_open_file(id self, SEL _cmd, NSApplication *app, NSString *filename) {
    (void)self;
    (void)_cmd;
    (void)app;
    if ([filename isKindOfClass:[NSString class]]) {
        velopad_dispatch_path(filename);
    }
    velopad_activate_app();
    return YES;
}

/* Cmd+Q / Dock Quit / logout: let the Rust app run its unsaved-changes flow and
   graceful shutdown (settings + crash-safe backup flush) before exiting.
   NSTerminateCancel == 0, NSTerminateNow == 1. */
static NSUInteger velopad_delegate_should_terminate(id self, SEL _cmd, NSApplication *app) {
    (void)self;
    (void)_cmd;
    (void)app;
    return velopad_should_terminate() ? 1 : 0;
}

void velopad_attach_delegate_open_methods(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        id strongDelegate = [app delegate];
        if (!strongDelegate) {
            return;
        }
        Class cls = object_getClass(strongDelegate);
        if (!cls) {
            return;
        }

        /* Add modern macOS openURLs: plus legacy openFiles: / openFile: so AppKit
           NEVER falls back to NSDocumentController with "cannot open files in format". */
        BOOL added = NO;
        added |= class_addMethod(
            cls,
            @selector(application:openURLs:),
            (IMP)velopad_delegate_open_urls,
            "v@:@@"
        );
        added |= class_addMethod(
            cls,
            @selector(application:openFiles:),
            (IMP)velopad_delegate_open_files,
            "v@:@@"
        );
        char openFileEnc[16];
        snprintf(openFileEnc, sizeof(openFileEnc), "%s@:@@", @encode(BOOL));
        added |= class_addMethod(
            cls,
            @selector(application:openFile:),
            (IMP)velopad_delegate_open_file,
            openFileEnc
        );
        char termEnc[16];
        snprintf(termEnc, sizeof(termEnc), "%s@:@", @encode(NSUInteger));
        added |= class_addMethod(
            cls,
            @selector(applicationShouldTerminate:),
            (IMP)velopad_delegate_should_terminate,
            termEnc
        );

        /* Crucial on macOS AppKit: NSApplication caches delegate respondsToSelector
           flags inside setDelegate:. Re-assigning the same delegate refreshes the cache! */
        if (added) {
            [app setDelegate:nil];
            [app setDelegate:strongDelegate];
        }
    }
}

/* ---- Services & Launch Notification Observer ---- */

@interface VeloPadOpenHandler : NSObject
- (void)onAppLaunching:(NSNotification *)note;
- (void)openInVeloPad:(NSPasteboard *)pboard
             userData:(NSString *)userData
                error:(NSString **)error;
- (void)openFolderAsWorkspace:(NSPasteboard *)pboard
                    userData:(NSString *)userData
                       error:(NSString **)error;
@end

@implementation VeloPadOpenHandler

- (void)onAppLaunching:(NSNotification *)note {
    (void)note;
    /* winit sets its NSApplicationDelegate before finishLaunching; attach our
       openURLs:/openFiles:/openFile: methods right before AppKit dispatches
       cold-launch Finder open events! */
    velopad_attach_delegate_open_methods();
    [[NSApplication sharedApplication] setServicesProvider:self];
}

- (void)openInVeloPad:(NSPasteboard *)pboard
             userData:(NSString *)userData
                error:(NSString **)error {
    (void)userData;
    (void)error;
    BOOL dispatched = NO;
    NSArray<Class> *classes = @[ [NSURL class] ];
    NSDictionary *options = @{ NSPasteboardURLReadingFileURLsOnlyKey : @YES };
    NSArray *urls = [pboard readObjectsForClasses:classes options:options];
    for (id obj in urls) {
        if ([obj isKindOfClass:[NSURL class]]) {
            velopad_dispatch_url((NSURL *)obj);
            dispatched = YES;
        }
    }
    if (!dispatched) {
        id filenames = [pboard propertyListForType:@"NSFilenamesPboardType"];
        if ([filenames isKindOfClass:[NSArray class]]) {
            for (id item in (NSArray *)filenames) {
                if ([item isKindOfClass:[NSString class]]) {
                    velopad_dispatch_path((NSString *)item);
                    dispatched = YES;
                }
            }
        }
    }
    velopad_activate_app();
}

- (void)openFolderAsWorkspace:(NSPasteboard *)pboard
                    userData:(NSString *)userData
                       error:(NSString **)error {
    /* Folders are opened as the workspace root by the Rust side. */
    [self openInVeloPad:pboard userData:userData error:error];
}

@end

static VeloPadOpenHandler *g_handler = nil;

extern void NSUpdateDynamicServices(void);

void velopad_install_macos_open_handler(void) {
    @autoreleasepool {
        NSApplication *app = [NSApplication sharedApplication];
        if (!g_handler) {
            g_handler = [[VeloPadOpenHandler alloc] init];
        }
        NSNotificationCenter *nc = [NSNotificationCenter defaultCenter];
        [nc addObserver:g_handler
               selector:@selector(onAppLaunching:)
                   name:NSApplicationWillFinishLaunchingNotification
                 object:nil];
        [nc addObserver:g_handler
               selector:@selector(onAppLaunching:)
                   name:NSApplicationDidFinishLaunchingNotification
                 object:nil];
        [app setServicesProvider:g_handler];
        NSUpdateDynamicServices();
        velopad_attach_delegate_open_methods();
    }
}

void velopad_reveal_in_finder(const char *utf8_path) {
    if (!utf8_path) return;
    @autoreleasepool {
        NSString *path = [NSString stringWithUTF8String:utf8_path];
        if (!path) return;
        NSURL *url = [NSURL fileURLWithPath:path];
        if (url) {
            [[NSWorkspace sharedWorkspace] activateFileViewerSelectingURLs:@[ url ]];
        }
    }
}

int velopad_trash_file(const char *utf8_path) {
    if (!utf8_path) return 0;
    @autoreleasepool {
        NSString *path = [NSString stringWithUTF8String:utf8_path];
        if (!path) return 0;
        NSURL *url = [NSURL fileURLWithPath:path];
        NSError *err = nil;
        BOOL ok = [[NSFileManager defaultManager] trashItemAtURL:url
                                                resultingItemURL:nil
                                                           error:&err];
        return ok ? 1 : 0;
    }
}

void velopad_detect_macos_lang(char *buf, int buf_len) {
    if (!buf || buf_len <= 1) return;
    buf[0] = '\0';
    @autoreleasepool {
        NSArray<NSString *> *langs = [NSLocale preferredLanguages];
        if (langs && [langs count] > 0) {
            NSString *first = [langs objectAtIndex:0];
            const char *utf8 = [first UTF8String];
            if (utf8) {
                strncpy(buf, utf8, (size_t)(buf_len - 1));
                buf[buf_len - 1] = '\0';
            }
        }
    }
}

/* Copy RTF + HTML + Plain Text simultaneously onto macOS generalPasteboard so
   Microsoft Word, Apple Pages, Notes, Confluence, and plain editors all paste
   with full rich formatting (or clean plain text fallback). */
int velopad_copy_rich_clipboard(
    const char *rtf_utf8,
    size_t rtf_len,
    const char *html_utf8,
    size_t html_len,
    const char *plain_utf8,
    size_t plain_len
) {
    @autoreleasepool {
        NSPasteboard *pb = [NSPasteboard generalPasteboard];
        if (!pb) return 0;
        [pb clearContents];
        BOOL any_ok = NO;
        if (rtf_utf8 && rtf_len > 0) {
            NSData *rtfData = [NSData dataWithBytes:rtf_utf8 length:rtf_len];
            if (rtfData && [pb setData:rtfData forType:@"public.rtf"]) {
                any_ok = YES;
            }
        }
        if (html_utf8 && html_len > 0) {
            NSData *htmlData = [NSData dataWithBytes:html_utf8 length:html_len];
            if (htmlData && [pb setData:htmlData forType:@"public.html"]) {
                any_ok = YES;
            }
        }
        if (plain_utf8 && plain_len > 0) {
            NSString *plainStr = [[NSString alloc] initWithBytes:plain_utf8
                                                          length:plain_len
                                                        encoding:NSUTF8StringEncoding];
            if (plainStr && [pb setString:plainStr forType:@"public.utf8-plain-text"]) {
                any_ok = YES;
            }
        }
        return any_ok ? 1 : 0;
    }
}
