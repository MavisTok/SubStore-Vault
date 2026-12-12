#import <Foundation/Foundation.h>
#import <Security/Security.h>
#import <TargetConditionals.h>
#import <WebKit/WebKit.h>
#if TARGET_OS_IOS
#import <UIKit/UIKit.h>
#else
#import <AppKit/AppKit.h>
#endif

// Never replace an existing key, including after a Keychain permission error.
OSStatus vault_device_key(const char *service, bool create, uint8_t out[32]) {
    @autoreleasepool {
        NSMutableDictionary *query = [@{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService: @(service),
            (__bridge id)kSecAttrAccount: @"vault-key-v1",
            (__bridge id)kSecReturnData: @YES,
        } mutableCopy];
        CFTypeRef result = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
        if (status == errSecItemNotFound && create) {
            status = SecRandomCopyBytes(kSecRandomDefault, 32, out);
            if (status != errSecSuccess) return status;
            [query removeObjectForKey:(__bridge id)kSecReturnData];
            query[(__bridge id)kSecValueData] = [NSData dataWithBytesNoCopy:out length:32 freeWhenDone:NO];
#if TARGET_OS_IOS
            query[(__bridge id)kSecAttrAccessible] = (__bridge id)kSecAttrAccessibleWhenUnlockedThisDeviceOnly;
#endif
            return SecItemAdd((__bridge CFDictionaryRef)query, NULL);
        }
        if (status != errSecSuccess) return status;
        NSData *data = CFBridgingRelease(result);
        if (data.length != 32) return errSecDecode;
        [data getBytes:out length:32];
        return errSecSuccess;
    }
}

void vault_configure_window(void *host_ptr, void *webview_ptr) {
    if (!host_ptr || !webview_ptr) return;
    WKWebView *webView = (__bridge WKWebView *)webview_ptr;
#if TARGET_OS_IOS
    UIViewController *host = (__bridge UIViewController *)host_ptr;
    host.view.backgroundColor = UIColor.systemBackgroundColor;
    webView.opaque = NO;
    webView.backgroundColor = UIColor.clearColor;
    webView.scrollView.backgroundColor = UIColor.clearColor;
    webView.scrollView.showsHorizontalScrollIndicator = NO;
    webView.scrollView.keyboardDismissMode = UIScrollViewKeyboardDismissModeInteractive;
#else
    NSWindow *window = (__bridge NSWindow *)host_ptr;
    window.styleMask |= NSWindowStyleMaskFullSizeContentView;
    window.titlebarAppearsTransparent = YES;
    window.titleVisibility = NSWindowTitleHidden;
    window.minSize = NSMakeSize(480, 560);

    __weak WKWebView *weakWeb = webView;
    void (^syncFullScreen)(BOOL) = ^(BOOL full) {
        NSString *js = [NSString stringWithFormat:
            @"document.documentElement.dataset.vaultFullscreen='%@';",
            full ? @"true" : @"false"];
        [weakWeb evaluateJavaScript:js completionHandler:nil];
    };
    syncFullScreen((window.styleMask & NSWindowStyleMaskFullScreen) != 0);
    NSNotificationCenter *nc = NSNotificationCenter.defaultCenter;
    [nc addObserverForName:NSWindowDidEnterFullScreenNotification
                    object:window
                     queue:NSOperationQueue.mainQueue
                usingBlock:^(__unused NSNotification *n) { syncFullScreen(YES); }];
    [nc addObserverForName:NSWindowDidExitFullScreenNotification
                    object:window
                     queue:NSOperationQueue.mainQueue
                usingBlock:^(__unused NSNotification *n) { syncFullScreen(NO); }];
#endif
}

typedef void (*VaultReply)(void *, const uint8_t *, size_t);
typedef void (^Completion)(NSString *);

#if TARGET_OS_IOS
@interface VaultEndpointController : UIViewController
@property(nonatomic, copy) Completion reply;
@property(nonatomic, strong) UITextField *field;
@property(nonatomic, strong) UIButton *revealBtn;
@end

@implementation VaultEndpointController
- (void)viewDidLoad {
    [super viewDidLoad];
    self.view.backgroundColor = UIColor.clearColor;

    UIVisualEffectView *sheetBg = [[UIVisualEffectView alloc]
        initWithEffect:[UIBlurEffect effectWithStyle:UIBlurEffectStyleSystemThickMaterial]];
    sheetBg.frame = self.view.bounds;
    sheetBg.autoresizingMask = UIViewAutoresizingFlexibleWidth | UIViewAutoresizingFlexibleHeight;
    [self.view addSubview:sheetBg];

    self.navigationItem.title = @"安全后端连接";
    self.navigationItem.leftBarButtonItem = [[UIBarButtonItem alloc]
        initWithBarButtonSystemItem:UIBarButtonSystemItemCancel target:self action:@selector(cancel)];
    UIBarButtonItem *doneItem = [[UIBarButtonItem alloc]
        initWithTitle:@"继续" style:UIBarButtonItemStyleDone target:self action:@selector(submit)];
    self.navigationItem.rightBarButtonItem = doneItem;

    UIImageSymbolConfiguration *iconCfg = [UIImageSymbolConfiguration
        configurationWithPointSize:16 weight:UIImageSymbolWeightSemibold];
    UIImageView *leadIcon = [[UIImageView alloc]
        initWithImage:[UIImage systemImageNamed:@"lock.shield.fill" withConfiguration:iconCfg]];
    leadIcon.tintColor = UIColor.systemBlueColor;
    leadIcon.contentMode = UIViewContentModeScaleAspectFit;

    UITextField *field = [UITextField new];
    self.field = field;
    field.placeholder = @"https://example.com/密钥路径";
    field.accessibilityLabel = @"后端连接地址";
    field.secureTextEntry = YES;
    field.font = [UIFont preferredFontForTextStyle:UIFontTextStyleBody];
    field.adjustsFontForContentSizeCategory = YES;
    field.autocapitalizationType = UITextAutocapitalizationTypeNone;
    field.autocorrectionType = UITextAutocorrectionTypeNo;
    field.spellCheckingType = UITextSpellCheckingTypeNo;
    field.keyboardType = UIKeyboardTypeURL;
    field.returnKeyType = UIReturnKeyDone;
    field.clearButtonMode = UITextFieldViewModeWhileEditing;
    [field addTarget:self action:@selector(submit) forControlEvents:UIControlEventEditingDidEndOnExit];

    UIButton *revealBtn = [UIButton buttonWithType:UIButtonTypeSystem];
    self.revealBtn = revealBtn;
    revealBtn.tintColor = UIColor.secondaryLabelColor;
    revealBtn.accessibilityLabel = @"显示或隐藏地址";
    [revealBtn setImage:[UIImage systemImageNamed:@"eye" withConfiguration:iconCfg]
               forState:UIControlStateNormal];
    [revealBtn addTarget:self action:@selector(toggleReveal) forControlEvents:UIControlEventTouchUpInside];

    UIVisualEffect *effect = [UIBlurEffect effectWithStyle:UIBlurEffectStyleSystemUltraThinMaterial];
    if (@available(iOS 26.0, *)) {
        UIGlassEffect *glass = [UIGlassEffect effectWithStyle:UIGlassEffectStyleRegular];
        glass.interactive = YES;
        effect = glass;
    }
    UIVisualEffectView *surface = [[UIVisualEffectView alloc] initWithEffect:effect];
    surface.layer.cornerRadius = 26;
    surface.clipsToBounds = YES;
    surface.layer.borderWidth = 0.5;
    surface.layer.borderColor = [UIColor.separatorColor colorWithAlphaComponent:0.35].CGColor;

    [surface.contentView addSubview:leadIcon];
    [surface.contentView addSubview:field];
    [surface.contentView addSubview:revealBtn];

    UIButtonConfiguration *pasteBtnCfg = [UIButtonConfiguration tintedButtonConfiguration];
    UIImageSymbolConfiguration *pasteCfg = [UIImageSymbolConfiguration
        configurationWithPointSize:13 weight:UIImageSymbolWeightMedium];
    pasteBtnCfg.image = [UIImage systemImageNamed:@"doc.on.clipboard" withConfiguration:pasteCfg];
    pasteBtnCfg.imagePadding = 6;
    pasteBtnCfg.title = @"粘贴剪贴板链接";
    pasteBtnCfg.cornerStyle = UIButtonConfigurationCornerStyleCapsule;
    pasteBtnCfg.contentInsets = NSDirectionalEdgeInsetsMake(7, 14, 7, 15);
    pasteBtnCfg.baseForegroundColor = UIColor.systemBlueColor;
    pasteBtnCfg.baseBackgroundColor = UIColor.systemBlueColor;
    UIButton *pasteBtn = [UIButton buttonWithConfiguration:pasteBtnCfg primaryAction:nil];
    [pasteBtn addTarget:self action:@selector(pasteClipboard) forControlEvents:UIControlEventTouchUpInside];

    UILabel *hint = [UILabel new];
    hint.text = @"支持完整后端 URL 或含 ?api= 的配置链接。地址直传系统加密保险箱，不经过网页内存。";
    hint.numberOfLines = 0;
    hint.font = [UIFont preferredFontForTextStyle:UIFontTextStyleFootnote];
    hint.adjustsFontForContentSizeCategory = YES;
    hint.textColor = UIColor.secondaryLabelColor;

    [self.view addSubview:surface];
    [self.view addSubview:pasteBtn];
    [self.view addSubview:hint];

    leadIcon.translatesAutoresizingMaskIntoConstraints = NO;
    field.translatesAutoresizingMaskIntoConstraints = NO;
    revealBtn.translatesAutoresizingMaskIntoConstraints = NO;
    surface.translatesAutoresizingMaskIntoConstraints = NO;
    pasteBtn.translatesAutoresizingMaskIntoConstraints = NO;
    hint.translatesAutoresizingMaskIntoConstraints = NO;

    [leadIcon setContentHuggingPriority:UILayoutPriorityRequired forAxis:UILayoutConstraintAxisHorizontal];
    [revealBtn setContentHuggingPriority:UILayoutPriorityRequired forAxis:UILayoutConstraintAxisHorizontal];

    UILayoutGuide *guide = self.view.safeAreaLayoutGuide;
    [NSLayoutConstraint activateConstraints:@[
        [surface.topAnchor constraintEqualToAnchor:guide.topAnchor constant:12],
        [surface.leadingAnchor constraintEqualToAnchor:guide.leadingAnchor constant:18],
        [surface.trailingAnchor constraintEqualToAnchor:guide.trailingAnchor constant:-18],
        [surface.heightAnchor constraintEqualToConstant:52],

        [leadIcon.leadingAnchor constraintEqualToAnchor:surface.contentView.leadingAnchor constant:16],
        [leadIcon.centerYAnchor constraintEqualToAnchor:surface.contentView.centerYAnchor],
        [leadIcon.widthAnchor constraintEqualToConstant:20],

        [field.leadingAnchor constraintEqualToAnchor:leadIcon.trailingAnchor constant:10],
        [field.trailingAnchor constraintEqualToAnchor:revealBtn.leadingAnchor constant:-6],
        [field.topAnchor constraintEqualToAnchor:surface.contentView.topAnchor],
        [field.bottomAnchor constraintEqualToAnchor:surface.contentView.bottomAnchor],

        [revealBtn.trailingAnchor constraintEqualToAnchor:surface.contentView.trailingAnchor constant:-10],
        [revealBtn.centerYAnchor constraintEqualToAnchor:surface.contentView.centerYAnchor],
        [revealBtn.widthAnchor constraintEqualToConstant:36],
        [revealBtn.heightAnchor constraintEqualToConstant:36],

        [pasteBtn.topAnchor constraintEqualToAnchor:surface.bottomAnchor constant:12],
        [pasteBtn.leadingAnchor constraintEqualToAnchor:surface.leadingAnchor constant:2],

        [hint.topAnchor constraintEqualToAnchor:pasteBtn.bottomAnchor constant:10],
        [hint.leadingAnchor constraintEqualToAnchor:surface.leadingAnchor constant:4],
        [hint.trailingAnchor constraintEqualToAnchor:surface.trailingAnchor constant:-4],
    ]];
}
- (void)viewDidAppear:(BOOL)animated {
    [super viewDidAppear:animated];
    [self.field becomeFirstResponder];
}
- (void)toggleReveal {
    BOOL next = !self.field.isSecureTextEntry;
    NSString *current = self.field.text;
    self.field.secureTextEntry = next;
    self.field.text = current;
    UIImageSymbolConfiguration *cfg = [UIImageSymbolConfiguration
        configurationWithPointSize:16 weight:UIImageSymbolWeightSemibold];
    [self.revealBtn setImage:[UIImage systemImageNamed:(next ? @"eye" : @"eye.slash") withConfiguration:cfg]
                    forState:UIControlStateNormal];
}
- (void)pasteClipboard {
    NSString *clip = [UIPasteboard.generalPasteboard.string
        stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (clip.length > 0) {
        self.field.text = clip;
    }
}
- (void)cancel { [self finish:nil]; }
- (void)submit { [self finish:self.field.text]; }
- (void)finish:(NSString *)value {
    Completion reply = self.reply;
    if (!reply) return;
    self.reply = nil;
    self.field.text = @"";
    [self dismissViewControllerAnimated:YES completion:^{ reply(value); }];
}
@end
#else
@interface VaultMacAccessory : NSView
@property(nonatomic, strong) NSSecureTextField *secureField;
@property(nonatomic, strong) NSTextField *plainField;
@property(nonatomic, strong) NSButton *revealBtn;
@property(nonatomic, assign) BOOL revealed;
- (NSString *)currentValue;
- (void)wipe;
@end

@implementation VaultMacAccessory
- (instancetype)init {
    self = [super initWithFrame:NSMakeRect(0, 0, 356, 78)];
    if (!self) return nil;

    NSView *pillHost = nil;
    NSView *pillContent = [[NSView alloc] initWithFrame:NSMakeRect(0, 0, 356, 42)];
    if (@available(macOS 26.0, *)) {
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:NSMakeRect(0, 34, 356, 42)];
        glass.cornerRadius = 21;
        glass.contentView = pillContent;
        pillHost = glass;
    } else {
        NSVisualEffectView *blur = [[NSVisualEffectView alloc] initWithFrame:NSMakeRect(0, 34, 356, 42)];
        blur.material = NSVisualEffectMaterialHUDWindow;
        blur.blendingMode = NSVisualEffectBlendingModeWithinWindow;
        blur.state = NSVisualEffectStateActive;
        blur.wantsLayer = YES;
        blur.layer.cornerRadius = 21;
        blur.layer.masksToBounds = YES;
        blur.layer.borderWidth = 1;
        blur.layer.borderColor = [NSColor.separatorColor colorWithAlphaComponent:0.4].CGColor;
        [blur addSubview:pillContent];
        pillHost = blur;
    }

    NSImageView *lockIcon = nil;
    if (@available(macOS 11.0, *)) {
        NSImage *img = [NSImage imageWithSystemSymbolName:@"lock.shield.fill"
                                 accessibilityDescription:nil];
        lockIcon = [NSImageView imageViewWithImage:img];
        lockIcon.contentTintColor = NSColor.controlAccentColor;
    } else {
        lockIcon = [[NSImageView alloc] initWithFrame:NSZeroRect];
    }
    lockIcon.frame = NSMakeRect(14, 11, 18, 20);

    NSRect fieldFrame = NSMakeRect(38, 10, 280, 22);
    NSSecureTextField *secure = [[NSSecureTextField alloc] initWithFrame:fieldFrame];
    secure.placeholderString = @"https://example.com/密钥路径";
    secure.accessibilityLabel = @"后端连接地址";
    secure.bordered = NO;
    secure.drawsBackground = NO;
    secure.focusRingType = NSFocusRingTypeNone;
    secure.font = [NSFont systemFontOfSize:13.5];
    secure.usesSingleLineMode = YES;
    if ([secure.cell respondsToSelector:@selector(setScrollable:)]) {
        secure.cell.scrollable = YES;
    }
    self.secureField = secure;

    NSTextField *plain = [[NSTextField alloc] initWithFrame:fieldFrame];
    plain.placeholderString = secure.placeholderString;
    plain.accessibilityLabel = secure.accessibilityLabel;
    plain.bordered = NO;
    plain.drawsBackground = NO;
    plain.focusRingType = NSFocusRingTypeNone;
    plain.font = secure.font;
    plain.usesSingleLineMode = YES;
    if ([plain.cell respondsToSelector:@selector(setScrollable:)]) {
        plain.cell.scrollable = YES;
    }
    plain.hidden = YES;
    self.plainField = plain;

    NSButton *reveal = [NSButton buttonWithTitle:@"显示" target:self action:@selector(toggleReveal)];
    reveal.bezelStyle = NSBezelStyleRecessed;
    reveal.bordered = NO;
    reveal.frame = NSMakeRect(318, 9, 30, 24);
    if (@available(macOS 11.0, *)) {
        NSImage *eye = [NSImage imageWithSystemSymbolName:@"eye" accessibilityDescription:@"显示地址"];
        if (eye) {
            reveal.image = eye;
            reveal.imagePosition = NSImageOnly;
        }
    }
    self.revealBtn = reveal;

    [pillContent addSubview:lockIcon];
    [pillContent addSubview:secure];
    [pillContent addSubview:plain];
    [pillContent addSubview:reveal];
    [self addSubview:pillHost];

    NSButton *pasteBtn = [NSButton buttonWithTitle:@"粘贴剪贴板地址" target:self action:@selector(pasteClipboard)];
    pasteBtn.bezelStyle = NSBezelStyleInline;
    pasteBtn.font = [NSFont systemFontOfSize:12 weight:NSFontWeightMedium];
    if (@available(macOS 11.0, *)) {
        NSImage *clipImg = [NSImage imageWithSystemSymbolName:@"doc.on.clipboard" accessibilityDescription:nil];
        if (clipImg) {
            pasteBtn.image = clipImg;
            pasteBtn.imagePosition = NSImageLeading;
        }
    }
    [pasteBtn sizeToFit];
    NSRect pf = pasteBtn.frame;
    pasteBtn.frame = NSMakeRect(4, 2, pf.size.width + 14, 22);
    [self addSubview:pasteBtn];

    return self;
}

- (void)toggleReveal {
    self.revealed = !self.revealed;
    if (self.revealed) {
        self.plainField.stringValue = self.secureField.stringValue;
        self.secureField.hidden = YES;
        self.plainField.hidden = NO;
        [self.window makeFirstResponder:self.plainField];
    } else {
        self.secureField.stringValue = self.plainField.stringValue;
        self.plainField.hidden = YES;
        self.secureField.hidden = NO;
        [self.window makeFirstResponder:self.secureField];
    }
    if (@available(macOS 11.0, *)) {
        NSImage *img = [NSImage imageWithSystemSymbolName:(self.revealed ? @"eye.slash" : @"eye")
                                 accessibilityDescription:nil];
        if (img) self.revealBtn.image = img;
    }
}

- (void)pasteClipboard {
    NSString *raw = [NSPasteboard.generalPasteboard stringForType:NSPasteboardTypeString];
    NSString *trimmed = [raw stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    if (trimmed.length == 0) return;
    self.secureField.stringValue = trimmed;
    self.plainField.stringValue = trimmed;
}

- (NSString *)currentValue {
    return self.revealed ? self.plainField.stringValue : self.secureField.stringValue;
}

- (void)wipe {
    self.secureField.stringValue = @"";
    self.plainField.stringValue = @"";
}
@end
#endif

// Called on the main thread. Return bytes directly to Rust, never to JavaScript.
void vault_prompt(void *parent, void *context, VaultReply finish) {
    Completion reply = ^(NSString *text) {
        finish(context, (const uint8_t *)text.UTF8String, [text lengthOfBytesUsingEncoding:NSUTF8StringEncoding]);
    };
#if TARGET_OS_IOS
    UIViewController *host = (__bridge UIViewController *)parent;
    if (!host.view.window || host.presentedViewController) return reply(nil);
    VaultEndpointController *form = [VaultEndpointController new];
    form.reply = reply;
    UINavigationController *sheet = [[UINavigationController alloc] initWithRootViewController:form];
    sheet.modalInPresentation = YES;
    UISheetPresentationController *spc = sheet.sheetPresentationController;
    if (spc) {
        spc.prefersGrabberVisible = YES;
        spc.preferredCornerRadius = 32;
        if (@available(iOS 16.0, *)) {
            UISheetPresentationControllerDetent *compact = [UISheetPresentationControllerDetent
                customDetentWithIdentifier:@"vault-compact"
                                  resolver:^CGFloat(__unused id<UISheetPresentationControllerDetentResolutionContext> ctx) {
                                      return 228.0;
                                  }];
            spc.detents = @[compact, UISheetPresentationControllerDetent.mediumDetent];
        } else {
            spc.detents = @[UISheetPresentationControllerDetent.mediumDetent];
        }
    }
    [host presentViewController:sheet animated:YES completion:nil];
#else
    NSWindow *host = (__bridge NSWindow *)parent;
    if (!host || host.attachedSheet) return reply(nil);
    NSAlert *alert = [NSAlert new];
    alert.messageText = @"安全后端连接";
    alert.informativeText = @"输入完整后端地址或粘贴含 ?api= 的配置链接。地址直传本机系统钥匙串加密保存。";
    [alert addButtonWithTitle:@"继续"];
    [alert addButtonWithTitle:@"取消"];
    VaultMacAccessory *accessory = [VaultMacAccessory new];
    alert.accessoryView = accessory;
    alert.window.initialFirstResponder = accessory.secureField;
    [alert beginSheetModalForWindow:host completionHandler:^(NSModalResponse response) {
        NSString *val = response == NSAlertFirstButtonReturn ? [accessory currentValue] : nil;
        [accessory wipe];
        reply(val);
    }];
#endif
}
