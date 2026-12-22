package io.github.isolson.corrosion.tv.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.AutofillNode
import androidx.compose.ui.autofill.AutofillType
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalAutofill
import androidx.compose.ui.platform.LocalAutofillTree
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.tv.material3.Text

/** Non-experimental autofill hint wrapper so callers don't need `@OptIn(ExperimentalComposeUiApi::class)`. */
enum class FieldAutofill { Username, Password }

/** Glass text field with optional Android password-manager autofill. tv-material has none, so this wraps BasicTextField. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
fun GlassField(
    value: String,
    onValueChange: (String) -> Unit,
    placeholder: String,
    modifier: Modifier = Modifier,
    width: Dp = 360.dp,
    password: Boolean = false,
    keyboard: KeyboardType = KeyboardType.Text,
    autofillHint: FieldAutofill? = null,
    onDone: () -> Unit = {},
) {
    var focused by remember { mutableStateOf(false) }
    val focusManager = LocalFocusManager.current
    val autofill = LocalAutofill.current
    val autofillTree = LocalAutofillTree.current
    val autofillNode = remember(autofillHint) {
        autofillHint?.let { hint ->
            val type = when (hint) {
                FieldAutofill.Username -> AutofillType.Username
                FieldAutofill.Password -> AutofillType.Password
            }
            AutofillNode(autofillTypes = listOf(type), onFill = { onValueChange(it) })
        }
    }
    if (autofillNode != null) {
        DisposableEffect(autofillNode) {
            autofillTree += autofillNode
            onDispose { autofillTree.children.remove(autofillNode.id) }
        }
    }
    BasicTextField(
        value = value,
        onValueChange = onValueChange,
        singleLine = true,
        textStyle = Tokens.Label.copy(color = Tokens.Text),
        cursorBrush = SolidColor(Color.White),
        visualTransformation = if (password) PasswordVisualTransformation() else VisualTransformation.None,
        keyboardOptions = KeyboardOptions(
            keyboardType = if (password) KeyboardType.Password else keyboard,
            imeAction = ImeAction.Done,
            autoCorrectEnabled = false,
        ),
        keyboardActions = KeyboardActions(onDone = { onDone() }),
        modifier = modifier
            .widthIn(max = width)
            .fillMaxWidth()
            .onGloballyPositioned { coords ->
                autofillNode?.boundingBox = coords.boundsInWindow()
            }
            .onFocusChanged { state ->
                focused = state.isFocused
                autofillNode?.let { node ->
                    if (state.isFocused) autofill?.requestAutofillForNode(node)
                    else autofill?.cancelAutofillForNode(node)
                }
            }
            // One line has no use for Up and Down; without this the D-pad cannot leave the field.
            .onPreviewKeyEvent { e ->
                if (e.type != KeyEventType.KeyDown) return@onPreviewKeyEvent false
                when (e.key) {
                    Key.DirectionDown -> focusManager.moveFocus(FocusDirection.Down)
                    Key.DirectionUp -> focusManager.moveFocus(FocusDirection.Up)
                    else -> false
                }
            },
        decorationBox = { inner ->
            Box(
                Modifier
                    .background(if (focused) Tokens.GlassStrong else Tokens.Glass, RoundedCornerShape(10.dp))
                    .border(if (focused) 1.5.dp else 1.dp, Color.White.copy(alpha = if (focused) .55f else .14f), RoundedCornerShape(10.dp))
                    .padding(horizontal = 14.dp, vertical = 10.dp),
            ) {
                if (value.isEmpty()) Text(placeholder, style = Tokens.Label, color = Tokens.Text3)
                inner()
            }
        },
    )
}
